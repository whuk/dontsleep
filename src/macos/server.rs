//! 도우미의 소켓 서버. 정해진 사용자의 정해진 명령만 처리한다.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::lease::{Lease, SleepSwitch};
use crate::protocol::{Request, Response};

const MAX_REQUEST: usize = 64;
const TIMEOUT: Duration = Duration::from_secs(2);

/// `stop`이 켜질 때까지 요청을 처리하고, 끝나기 전에 원래 설정으로 되돌린다.
pub fn serve<S: SleepSwitch>(
    listener: &UnixListener,
    uid: u32,
    lease: &mut Lease<S>,
    stop: &AtomicBool,
) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    while !stop.load(Ordering::SeqCst) {
        wait_readable(listener);
        if let Ok((conn, _)) = listener.accept()
            && let Err(e) = answer(conn, uid, lease)
        {
            eprintln!("요청 처리 실패: {e}");
        }
        if let Err(e) = lease.tick(Instant::now()) {
            eprintln!("되돌리기 실패, 다시 시도함: {e}");
        }
    }
    lease.restore()
}

/// 연결이 오거나 1초가 지날 때까지 기다린다. 1초마다 깨어 임대 만료와 `stop`을 확인한다.
fn wait_readable(listener: &UnixListener) {
    let mut fd = libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: 살아 있는 pollfd 하나를 넘긴다. 신호로 중단돼도 바깥 반복이 다시 부른다.
    unsafe { libc::poll(&mut fd, 1, 1000) };
}

fn answer<S: SleepSwitch>(mut conn: UnixStream, uid: u32, lease: &mut Lease<S>) -> io::Result<()> {
    if peer_uid(&conn)? != uid {
        return Err(io::Error::other("허용되지 않은 사용자"));
    }
    conn.set_nonblocking(false)?; // 듣는 소켓의 설정을 물려받는다
    conn.set_write_timeout(Some(TIMEOUT))?;
    let reply = match read_line(&mut conn)?.as_deref().and_then(Request::parse) {
        Some(req) => lease.handle(req, Instant::now()),
        None => Response::Err("알 수 없는 명령".into()),
    };
    conn.write_all(reply.to_line().as_bytes())
}

/// 한 줄을 통틀어 2초 안에 읽는다. 너무 길거나 끝이 없으면 `None`.
fn read_line(conn: &mut UnixStream) -> io::Result<Option<String>> {
    let deadline = Instant::now() + TIMEOUT;
    let mut buf = [0u8; MAX_REQUEST];
    let mut len = 0;
    while len < buf.len() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        conn.set_read_timeout(Some(left))?;
        let n = conn.read(&mut buf[len..])?;
        len += n;
        if n == 0 || buf[..len].ends_with(b"\n") {
            break;
        }
    }
    let line = &buf[..len];
    Ok(line
        .ends_with(b"\n")
        .then(|| String::from_utf8_lossy(line).into_owned()))
}

fn peer_uid(conn: &UnixStream) -> io::Result<u32> {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: 살아 있는 소켓과 지역 변수의 주소를 넘긴다.
    match unsafe { libc::getpeereid(conn.as_raw_fd(), &mut uid, &mut gid) } {
        0 => Ok(uid),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::client;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};

    #[derive(Clone, Default)]
    struct Fake(Arc<AtomicBool>);

    impl SleepSwitch for Fake {
        fn sleep_disabled(&self) -> io::Result<bool> {
            Ok(self.0.load(Ordering::SeqCst))
        }
        fn set_sleep_disabled(&mut self, on: bool) -> io::Result<()> {
            self.0.store(on, Ordering::SeqCst);
            Ok(())
        }
        fn sleep_now(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct Running {
        socket: PathBuf,
        disabled: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
        _dir: tempfile::TempDir,
    }

    impl Running {
        fn start(uid: u32) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let socket = dir.path().join("s");
            let marker = dir.path().join("held");
            let listener = UnixListener::bind(&socket).unwrap();
            let fake = Fake::default();
            let disabled = fake.0.clone();
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            let thread = thread::spawn(move || {
                let mut lease = Lease::open(fake, marker).unwrap();
                serve(&listener, uid, &mut lease, &flag).unwrap();
            });
            Self {
                socket,
                disabled,
                stop,
                thread: Some(thread),
                _dir: dir,
            }
        }
        fn is_disabled(&self) -> bool {
            self.disabled.load(Ordering::SeqCst)
        }
        fn stop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            self.thread.take().unwrap().join().unwrap();
        }
    }

    fn me() -> u32 {
        unsafe { libc::getuid() }
    }

    #[test]
    fn owner_can_hold_and_release() {
        let mut server = Running::start(me());
        assert_eq!(
            client::send(&server.socket, Request::Hold).unwrap(),
            Response::Held
        );
        assert!(server.is_disabled());
        assert_eq!(
            client::send(&server.socket, Request::Release).unwrap(),
            Response::Released
        );
        assert!(!server.is_disabled());
        server.stop();
    }

    #[test]
    fn other_user_is_refused() {
        let mut server = Running::start(me() + 1);
        assert!(client::send(&server.socket, Request::Hold).is_err());
        assert!(!server.is_disabled());
        server.stop();
    }

    #[test]
    fn unknown_or_long_request_changes_nothing() {
        let mut server = Running::start(me());
        for text in ["HOLD; rm -rf /\n".to_string(), "HOLD".repeat(100) + "\n"] {
            let mut conn = UnixStream::connect(&server.socket).unwrap();
            let _ = conn.write_all(text.as_bytes());
            let mut reply = String::new();
            let _ = conn.read_to_string(&mut reply);
            assert!(!reply.starts_with("OK"), "{reply}");
        }
        assert!(!server.is_disabled());
        server.stop();
    }

    #[test]
    fn silent_client_does_not_block_others() {
        let mut server = Running::start(me());
        let _silent = UnixStream::connect(&server.socket).unwrap();
        thread::sleep(Duration::from_millis(2500));
        assert_eq!(
            client::send(&server.socket, Request::Hold).unwrap(),
            Response::Held
        );
        server.stop();
    }

    #[test]
    fn stopping_restores() {
        let mut server = Running::start(me());
        client::send(&server.socket, Request::Hold).unwrap();
        assert!(server.is_disabled());
        server.stop();
        assert!(!server.is_disabled());
    }
}
