//! root로 도는 도우미. launchd가 띄우며, 설치한 사용자의 앱하고만 이야기한다.

#[cfg(target_os = "macos")]
mod helper {
    use std::ffi::CString;
    use std::fs::DirBuilder;
    use std::io;
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::net::UnixListener;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};

    use dontsleep::lease::Lease;
    use dontsleep::macos::{pmset::Pmset, server};
    use dontsleep::protocol::SOCKET;

    const STATE_DIR: &str = "/var/db/dontsleep";

    static STOP: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_signal(_: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }

    pub fn run(uid: u32) -> io::Result<()> {
        // SAFETY: 처리 함수는 원자 변수만 건드린다. umask는 소켓이 잠깐이라도 열려 있지 않게 한다.
        unsafe {
            if libc::geteuid() != 0 {
                return Err(io::Error::other("root로 실행해야 합니다"));
            }
            let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            libc::signal(libc::SIGTERM, handler);
            libc::signal(libc::SIGINT, handler);
            libc::umask(0o077);
        }
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(STATE_DIR)?;
        // 소켓을 열기 전에, 지난 실행이 남긴 설정부터 되돌린다.
        let mut lease = Lease::open(Pmset, Path::new(STATE_DIR).join("held"))?;

        match std::fs::remove_file(SOCKET) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let listener = UnixListener::bind(SOCKET)?;
        let path = CString::new(SOCKET)?;
        // SAFETY: path는 호출이 끝날 때까지 살아 있다.
        if unsafe { libc::chown(path.as_ptr(), uid, 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let result = server::serve(&listener, uid, &mut lease, &STOP);
        let _ = std::fs::remove_file(SOCKET);
        result
    }
}

#[cfg(target_os = "macos")]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let uid = match args.as_slice() {
        [flag, uid] if flag == "--uid" => uid.parse().ok(),
        _ => None,
    };
    let Some(uid) = uid else {
        eprintln!("사용법: dontsleep-helper --uid <숫자>");
        std::process::exit(64);
    };
    if let Err(e) = helper::run(uid) {
        eprintln!("dontsleep-helper: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("macOS 전용입니다");
    std::process::exit(1);
}
