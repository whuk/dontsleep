//! 잠자기 방지를 빌려주는 규칙. 앱이 갱신을 멈추면 원래 값으로 되돌린다.

use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::protocol::{Request, Response};

/// 마지막 `HOLD` 뒤 잠자기 방지를 유지하는 시간.
pub const LEASE: Duration = Duration::from_secs(30);

/// 시스템의 잠자기 방지 스위치.
pub trait SleepSwitch {
    fn sleep_disabled(&self) -> io::Result<bool>;
    fn set_sleep_disabled(&mut self, on: bool) -> io::Result<()>;
    fn sleep_now(&mut self) -> io::Result<()>;
}

pub struct Lease<S> {
    switch: S,
    /// 바꾸기 전 값을 적어 두는 파일. 있으면 우리가 설정을 바꾼 상태다.
    marker: PathBuf,
    expires: Option<Instant>,
}

impl<S: SleepSwitch> Lease<S> {
    /// 지난 실행이 되돌리지 못하고 끝났다면 먼저 되돌린다.
    pub fn open(switch: S, marker: PathBuf) -> io::Result<Self> {
        let mut lease = Self {
            switch,
            marker,
            expires: None,
        };
        lease.restore()?;
        Ok(lease)
    }

    pub fn handle(&mut self, req: Request, now: Instant) -> Response {
        let result = match req {
            Request::Hold => self.hold(now),
            Request::Release => self.restore(),
            Request::Sleep => self.restore().and_then(|()| self.switch.sleep_now()),
            Request::Status => Ok(()),
        };
        match result {
            Err(e) => Response::Err(e.to_string()),
            Ok(()) if self.is_held() => Response::Held,
            Ok(()) => Response::Released,
        }
    }

    /// 갱신이 끊겼으면 되돌린다. 실패하면 다음 호출에서 다시 시도한다.
    pub fn tick(&mut self, now: Instant) -> io::Result<()> {
        match self.expires {
            Some(expires) if now >= expires => self.restore(),
            _ => Ok(()),
        }
    }

    pub fn is_held(&self) -> bool {
        self.expires.is_some()
    }

    pub fn restore(&mut self) -> io::Result<()> {
        match std::fs::read_to_string(&self.marker) {
            Ok(original) => {
                // 내용이 깨졌으면 잠들 수 있는 쪽이 안전하다.
                self.change(original.trim() == "1")?;
                std::fs::remove_file(&self.marker)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.expires = None;
        Ok(())
    }

    fn hold(&mut self, now: Instant) -> io::Result<()> {
        if let Err(e) = self.apply() {
            if self.restore().is_err() {
                self.expires = Some(now); // 다음 tick부터 되돌릴 때까지 다시 시도한다
            }
            return Err(e);
        }
        self.expires = Some(now + LEASE);
        Ok(())
    }

    fn apply(&mut self) -> io::Result<()> {
        let disabled = self.switch.sleep_disabled()?;
        if !self.marker.exists() {
            // 바꾸기 전에 적어야 중간에 죽어도 되돌릴 수 있다.
            let mut file = File::create(&self.marker)?;
            file.write_all(if disabled { b"1" } else { b"0" })?;
            file.sync_all()?;
        }
        if !disabled {
            self.change(true)?;
        }
        Ok(())
    }

    /// 바꾼 뒤 다시 읽어 확인한다.
    fn change(&mut self, on: bool) -> io::Result<()> {
        self.switch.set_sleep_disabled(on)?;
        if self.switch.sleep_disabled()? != on {
            return Err(io::Error::other("잠자기 설정이 바뀌지 않음"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct State {
        disabled: bool,
        stuck: bool,
        fail_set: bool,
        applies_despite_error: bool,
        calls: Vec<&'static str>,
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<State>>);

    impl SleepSwitch for Fake {
        fn sleep_disabled(&self) -> io::Result<bool> {
            Ok(self.0.borrow().disabled)
        }
        fn set_sleep_disabled(&mut self, on: bool) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            state.calls.push(if on { "on" } else { "off" });
            if state.fail_set {
                if on && state.applies_despite_error {
                    state.disabled = true;
                }
                return Err(io::Error::other("실패"));
            }
            if !state.stuck {
                state.disabled = on;
            }
            Ok(())
        }
        fn sleep_now(&mut self) -> io::Result<()> {
            self.0.borrow_mut().calls.push("sleep");
            Ok(())
        }
    }

    struct Bench {
        fake: Fake,
        marker: PathBuf,
        start: Instant,
        _dir: tempfile::TempDir,
    }

    impl Bench {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            Self {
                fake: Fake::default(),
                marker: dir.path().join("held"),
                start: Instant::now(),
                _dir: dir,
            }
        }
        fn open(&self) -> Lease<Fake> {
            Lease::open(self.fake.clone(), self.marker.clone()).unwrap()
        }
        fn t(&self, secs: u64) -> Instant {
            self.start + Duration::from_secs(secs)
        }
        fn disabled(&self) -> bool {
            self.fake.0.borrow().disabled
        }
    }

    #[test]
    fn hold_sets_and_reports_held() {
        let b = Bench::new();
        let mut lease = b.open();
        assert_eq!(lease.handle(Request::Hold, b.t(0)), Response::Held);
        assert!(b.disabled());
        assert_eq!(std::fs::read_to_string(&b.marker).unwrap(), "0");
        assert_eq!(lease.handle(Request::Status, b.t(1)), Response::Held);
    }

    #[test]
    fn hold_reports_err_when_not_applied() {
        let b = Bench::new();
        let mut lease = b.open();
        b.fake.0.borrow_mut().stuck = true;
        assert!(matches!(
            lease.handle(Request::Hold, b.t(0)),
            Response::Err(_)
        ));
        assert!(!b.marker.exists());
        assert_eq!(lease.handle(Request::Status, b.t(0)), Response::Released);
    }

    #[test]
    fn expires_after_30s_without_heartbeat() {
        let b = Bench::new();
        let mut lease = b.open();
        lease.handle(Request::Hold, b.t(0));
        lease.tick(b.t(29)).unwrap();
        assert!(b.disabled());
        lease.tick(b.t(30)).unwrap();
        assert!(!b.disabled());
        assert!(!b.marker.exists());
    }

    #[test]
    fn heartbeat_extends() {
        let b = Bench::new();
        let mut lease = b.open();
        lease.handle(Request::Hold, b.t(0));
        lease.handle(Request::Hold, b.t(20));
        lease.tick(b.t(49)).unwrap();
        assert!(b.disabled());
        lease.tick(b.t(50)).unwrap();
        assert!(!b.disabled());
    }

    #[test]
    fn status_does_not_extend() {
        let b = Bench::new();
        let mut lease = b.open();
        lease.handle(Request::Hold, b.t(0));
        lease.handle(Request::Status, b.t(20));
        lease.tick(b.t(30)).unwrap();
        assert!(!b.disabled());
    }

    #[test]
    fn startup_restores_leftover_marker() {
        for leftover in ["0", ""] {
            let b = Bench::new();
            b.fake.0.borrow_mut().disabled = true;
            std::fs::write(&b.marker, leftover).unwrap();
            b.open();
            assert!(!b.disabled());
            assert!(!b.marker.exists());
        }
    }

    #[test]
    fn startup_without_marker_changes_nothing() {
        let b = Bench::new();
        b.fake.0.borrow_mut().disabled = true;
        b.open();
        assert!(b.disabled());
        assert!(b.fake.0.borrow().calls.is_empty());
    }

    #[test]
    fn restores_preexisting_true() {
        let b = Bench::new();
        b.fake.0.borrow_mut().disabled = true;
        let mut lease = b.open();
        lease.handle(Request::Hold, b.t(0));
        lease.handle(Request::Hold, b.t(5));
        assert_eq!(lease.handle(Request::Release, b.t(6)), Response::Released);
        assert!(b.disabled());
    }

    #[test]
    fn sleep_restores_then_sleeps() {
        let b = Bench::new();
        let mut lease = b.open();
        lease.handle(Request::Hold, b.t(0));
        assert_eq!(lease.handle(Request::Sleep, b.t(1)), Response::Released);
        assert_eq!(b.fake.0.borrow().calls, ["on", "off", "sleep"]);
    }

    #[test]
    fn failed_restore_is_retried() {
        let b = Bench::new();
        let mut lease = b.open();
        lease.handle(Request::Hold, b.t(0));
        b.fake.0.borrow_mut().fail_set = true;
        assert!(matches!(
            lease.handle(Request::Release, b.t(1)),
            Response::Err(_)
        ));
        assert!(lease.is_held());
        assert!(lease.tick(b.t(30)).is_err());
        assert!(b.marker.exists());
        b.fake.0.borrow_mut().fail_set = false;
        lease.tick(b.t(31)).unwrap();
        assert!(!b.disabled());
        assert!(!lease.is_held());
    }

    #[test]
    fn restore_that_did_not_apply_is_retried() {
        let b = Bench::new();
        let mut lease = b.open();
        lease.handle(Request::Hold, b.t(0));
        b.fake.0.borrow_mut().stuck = true;
        assert!(matches!(
            lease.handle(Request::Release, b.t(1)),
            Response::Err(_)
        ));
        assert_eq!(std::fs::read_to_string(&b.marker).unwrap(), "0");
        b.fake.0.borrow_mut().stuck = false;
        lease.tick(b.t(30)).unwrap();
        assert!(!b.disabled());
    }

    #[test]
    fn failed_rollback_of_first_hold_is_retried() {
        let b = Bench::new();
        let mut lease = b.open();
        // 켜졌지만 pmset이 실패했다고 알리고, 되돌리기도 실패하는 경우
        b.fake.0.borrow_mut().fail_set = true;
        b.fake.0.borrow_mut().applies_despite_error = true;
        assert!(matches!(
            lease.handle(Request::Hold, b.t(0)),
            Response::Err(_)
        ));
        assert!(b.disabled());
        b.fake.0.borrow_mut().fail_set = false;
        lease.tick(b.t(1)).unwrap();
        assert!(!b.disabled());
        assert!(!b.marker.exists());
    }
}
