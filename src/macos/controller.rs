//! 읽은 상태를 규칙에 넣고, 도우미에게 보낼 명령과 화면에 보일 내용을 정한다.

use std::io;
use std::time::Instant;

use super::sensors::Reading;
use crate::policy::{Decision, Inputs, Policy};
use crate::protocol::{Request, Response};

/// 실제 맥과 테스트용 가짜를 바꿔 끼우는 자리.
pub trait Device {
    fn read(&mut self) -> io::Result<Reading>;
    fn send(&mut self, req: Request) -> io::Result<Response>;
    fn display_off(&mut self);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// 잠자기 방지가 실제로 걸린 것을 확인했는지. 아이콘을 채우는 기준.
    pub active: bool,
    pub status: String,
}

#[derive(Default)]
pub struct Controller {
    policy: Policy,
    held: bool,
    /// 잠자기 명령을 보내야 하는데 아직 확인을 못 받았는지.
    sleep_pending: bool,
    display_off_sent: bool,
}

impl Controller {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tick(&mut self, wanted: bool, now: Instant, device: &mut impl Device) -> View {
        let reading = match device.read() {
            Ok(reading) => reading,
            // 상태를 모르면 갱신하지 않는다. 도우미가 곧 원래대로 되돌린다.
            Err(e) => return View::off(format!("적용 실패: {e}")),
        };
        if !reading.lid_closed {
            self.display_off_sent = false;
        }
        let input = Inputs {
            wanted,
            lid_closed: reading.lid_closed,
            on_ac: reading.on_ac,
            thermal: reading.thermal,
        };
        match self.policy.step(input, now) {
            Decision::Hold => {
                self.sleep_pending = false;
                return self.hold(reading.lid_closed, now, device);
            }
            Decision::Release => {}
            Decision::ReleaseAndSleep => self.sleep_pending = self.held,
        }
        if !wanted || !reading.lid_closed {
            self.sleep_pending = false;
        }
        self.release(wanted, device)
    }

    /// 앱을 끝내기 전에 원래 설정으로 되돌린다.
    pub fn shutdown(&mut self, device: &mut impl Device) {
        if self.held {
            let _ = device.send(Request::Release); // 실패해도 도우미의 임대가 끝나며 되돌아간다
            self.held = false;
        }
    }

    fn hold(&mut self, lid_closed: bool, now: Instant, device: &mut impl Device) -> View {
        // 응답을 못 받았어도 적용됐을 수 있으니 나중에 해제한다.
        self.held = true;
        match device.send(Request::Hold) {
            Ok(Response::Held) => {}
            Ok(Response::Released) => return View::off("적용 실패: 도우미가 거절했습니다"),
            Ok(Response::Err(why)) => return View::off(format!("적용 실패: {why}")),
            Err(e) if is_missing(&e) => {
                self.held = false;
                return View::off("도우미가 설치되지 않음");
            }
            Err(e) => return View::off(format!("적용 실패: {e}")),
        }
        if !device.read().is_ok_and(|r| r.sleep_disabled) {
            return View::off("적용 실패: 설정이 바뀌지 않았습니다");
        }
        if lid_closed && !self.display_off_sent {
            device.display_off();
            self.display_off_sent = true;
        }
        let status = match self.policy.grace_left(now) {
            Some(left) => format!("배터리 - {}분 뒤 잠자기 허용", left.as_secs().div_ceil(60)),
            None => "켜짐 - 덮개를 닫아도 됩니다".into(),
        };
        View {
            active: true,
            status,
        }
    }

    fn release(&mut self, wanted: bool, device: &mut impl Device) -> View {
        if self.held || self.sleep_pending {
            let req = if self.sleep_pending {
                Request::Sleep
            } else {
                Request::Release
            };
            match device.send(req) {
                Ok(Response::Released) => {
                    self.held = false;
                    self.sleep_pending = false;
                }
                // 도우미가 사라졌다면 다시 뜰 때 스스로 되돌린다.
                Err(e) if is_missing(&e) => self.held = false,
                _ => return View::off("해제 실패 - 다시 시도하는 중"),
            }
        }
        if device.read().is_ok_and(|r| r.sleep_disabled) {
            return View::off("주의: 시스템의 잠자기 방지가 켜져 있음");
        }
        View::off(match (wanted, self.policy.is_hot()) {
            (false, _) => "꺼짐",
            (true, true) => "과열로 해제됨",
            (true, false) => "배터리 사용 중 - 잠자기 허용됨",
        })
    }
}

impl View {
    pub fn off(status: impl Into<String>) -> Self {
        Self {
            active: false,
            status: status.into(),
        }
    }
}

fn is_missing(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::Thermal;
    use std::time::Duration;

    /// 도우미가 연결된 맥을 흉내 낸다.
    struct Fake {
        lid_closed: bool,
        on_ac: bool,
        thermal: Thermal,
        sleep_disabled: bool,
        helper: Result<(), io::ErrorKind>,
        applies: bool,
        sent: Vec<Request>,
        display_offs: usize,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                lid_closed: false,
                on_ac: true,
                thermal: Thermal::Ok,
                sleep_disabled: false,
                helper: Ok(()),
                applies: true,
                sent: vec![],
                display_offs: 0,
            }
        }
    }

    impl Device for Fake {
        fn read(&mut self) -> io::Result<Reading> {
            Ok(Reading {
                lid_closed: self.lid_closed,
                on_ac: self.on_ac,
                thermal: self.thermal,
                sleep_disabled: self.sleep_disabled,
            })
        }
        fn send(&mut self, req: Request) -> io::Result<Response> {
            self.sent.push(req);
            self.helper.map_err(io::Error::from)?;
            match req {
                Request::Hold => self.sleep_disabled = self.applies,
                Request::Release | Request::Sleep => self.sleep_disabled = false,
                Request::Status => {}
            }
            Ok(if req == Request::Hold {
                Response::Held
            } else {
                Response::Released
            })
        }
        fn display_off(&mut self) {
            self.display_offs += 1;
        }
    }

    fn view(active: bool, status: &str) -> View {
        View {
            active,
            status: status.into(),
        }
    }

    #[test]
    fn on_holds_and_fills_icon() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        assert_eq!(
            c.tick(true, Instant::now(), &mut d),
            view(true, "켜짐 - 덮개를 닫아도 됩니다")
        );
        assert_eq!(d.sent, [Request::Hold]);
    }

    #[test]
    fn every_tick_renews_the_lease() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        for _ in 0..3 {
            c.tick(true, Instant::now(), &mut d);
        }
        assert_eq!(d.sent, [Request::Hold; 3]);
    }

    #[test]
    fn icon_stays_empty_when_setting_did_not_apply() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        d.applies = false;
        let got = c.tick(true, Instant::now(), &mut d);
        assert_eq!(got, view(false, "적용 실패: 설정이 바뀌지 않았습니다"));
    }

    #[test]
    fn missing_helper_is_reported() {
        for kind in [io::ErrorKind::NotFound, io::ErrorKind::ConnectionRefused] {
            let (mut c, mut d) = (Controller::new(), Fake::new());
            d.helper = Err(kind);
            assert_eq!(
                c.tick(true, Instant::now(), &mut d),
                view(false, "도우미가 설치되지 않음")
            );
        }
    }

    #[test]
    fn silent_helper_is_reported() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        d.helper = Err(io::ErrorKind::WouldBlock);
        let got = c.tick(true, Instant::now(), &mut d);
        assert!(!got.active);
        assert!(got.status.starts_with("적용 실패: "), "{}", got.status);
    }

    #[test]
    fn off_releases_once() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        c.tick(true, Instant::now(), &mut d);
        d.sent.clear();
        for _ in 0..3 {
            assert_eq!(c.tick(false, Instant::now(), &mut d), view(false, "꺼짐"));
        }
        assert_eq!(d.sent, [Request::Release]);
    }

    #[test]
    fn failed_release_is_retried_and_shown() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        c.tick(true, Instant::now(), &mut d);
        d.sent.clear();
        d.helper = Err(io::ErrorKind::WouldBlock);
        assert_eq!(
            c.tick(false, Instant::now(), &mut d),
            view(false, "해제 실패 - 다시 시도하는 중")
        );
        d.helper = Ok(());
        assert_eq!(c.tick(false, Instant::now(), &mut d), view(false, "꺼짐"));
        assert_eq!(d.sent, [Request::Release; 2]);
    }

    #[test]
    fn battery_shows_minutes_then_sleeps() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        let start = Instant::now();
        d.lid_closed = true;
        d.on_ac = false;
        assert_eq!(
            c.tick(true, start, &mut d),
            view(true, "배터리 - 10분 뒤 잠자기 허용")
        );
        let late = start + Duration::from_secs(541);
        assert_eq!(
            c.tick(true, late, &mut d),
            view(true, "배터리 - 1분 뒤 잠자기 허용")
        );
        let end = start + Duration::from_secs(600);
        assert_eq!(
            c.tick(true, end, &mut d),
            view(false, "배터리 사용 중 - 잠자기 허용됨")
        );
        assert_eq!(d.sent.last(), Some(&Request::Sleep));
    }

    #[test]
    fn heat_releases_and_is_shown() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        c.tick(true, Instant::now(), &mut d);
        d.thermal = Thermal::Critical;
        assert_eq!(
            c.tick(true, Instant::now(), &mut d),
            view(false, "과열로 해제됨")
        );
        assert_eq!(d.sent.last(), Some(&Request::Release));
    }

    #[test]
    fn display_turns_off_once_per_lid_close() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        c.tick(true, Instant::now(), &mut d);
        assert_eq!(d.display_offs, 0);
        d.lid_closed = true;
        c.tick(true, Instant::now(), &mut d);
        c.tick(true, Instant::now(), &mut d);
        assert_eq!(d.display_offs, 1);
        d.lid_closed = false;
        c.tick(true, Instant::now(), &mut d);
        d.lid_closed = true;
        c.tick(true, Instant::now(), &mut d);
        assert_eq!(d.display_offs, 2);
    }

    #[test]
    fn display_untouched_when_off() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        d.lid_closed = true;
        c.tick(false, Instant::now(), &mut d);
        assert_eq!(d.display_offs, 0);
    }

    #[test]
    fn shutdown_releases_only_when_held() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        c.shutdown(&mut d);
        assert_eq!(d.sent, []);
        c.tick(true, Instant::now(), &mut d);
        c.shutdown(&mut d);
        assert_eq!(d.sent, [Request::Hold, Request::Release]);
    }

    /// 유예가 끝나 잠자기를 보내야 하는 순간까지 진행한다.
    fn until_expiry(c: &mut Controller, d: &mut Fake) -> Instant {
        let start = Instant::now();
        d.lid_closed = true;
        d.on_ac = false;
        c.tick(true, start, d);
        d.sent.clear();
        start + Duration::from_secs(600)
    }

    #[test]
    fn failed_sleep_is_retried() {
        let (mut c, mut d) = (Controller::new(), Fake::new());
        let end = until_expiry(&mut c, &mut d);
        d.helper = Err(io::ErrorKind::WouldBlock);
        c.tick(true, end, &mut d);
        d.helper = Ok(());
        c.tick(true, end, &mut d);
        c.tick(true, end, &mut d);
        assert_eq!(d.sent, [Request::Sleep, Request::Sleep]);
    }

    #[test]
    fn pending_sleep_is_cancelled_by_opening_lid_or_switching_off() {
        for (wanted, lid_closed, expected) in [
            (true, false, Request::Hold),
            (false, true, Request::Release),
        ] {
            let (mut c, mut d) = (Controller::new(), Fake::new());
            let end = until_expiry(&mut c, &mut d);
            d.helper = Err(io::ErrorKind::WouldBlock);
            c.tick(true, end, &mut d);
            d.helper = Ok(());
            d.lid_closed = lid_closed;
            c.tick(wanted, end, &mut d);
            assert_eq!(d.sent, [Request::Sleep, expected]);
        }
    }

    #[test]
    fn leftover_prevention_is_never_shown_as_plain_off() {
        let warning = view(false, "주의: 시스템의 잠자기 방지가 켜져 있음");
        // 켜기 전부터 남아 있던 경우
        let (mut c, mut d) = (Controller::new(), Fake::new());
        d.sleep_disabled = true;
        assert_eq!(c.tick(false, Instant::now(), &mut d), warning);
        // 켜진 동안 도우미가 사라진 경우
        let (mut c, mut d) = (Controller::new(), Fake::new());
        c.tick(true, Instant::now(), &mut d);
        d.helper = Err(io::ErrorKind::ConnectionRefused);
        assert_eq!(c.tick(false, Instant::now(), &mut d), warning);
    }
}
