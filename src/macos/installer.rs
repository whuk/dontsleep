//! 앱 묶음에 든 스크립트로 도우미를 설치한다. 암호는 macOS의 관리자 암호 창이 받는다.

use std::io;
use std::path::Path;
use std::process::Command;

pub const HELPER: &str = "/Library/PrivilegedHelperTools/com.dontsleep.helper";

pub fn is_installed() -> bool {
    Path::new(HELPER).exists()
}

/// 사용자가 취소하면 `Ok(false)`.
pub fn install(exe: &Path) -> io::Result<bool> {
    let contents = exe.parent().and_then(Path::parent);
    let (helper, script) = match contents {
        Some(dir) => (
            dir.join("MacOS/dontsleep-helper"),
            dir.join("Resources/install-helper.sh"),
        ),
        None => return Err(io::Error::other("앱 위치를 알 수 없습니다")),
    };
    if !helper.exists() || !script.exists() {
        return Err(io::Error::other(
            "dontsleep.app으로 실행해야 설치할 수 있습니다",
        ));
    }
    // SAFETY: 인자도 실패도 없는 호출이다.
    let uid = unsafe { libc::getuid() }.to_string();
    let out = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "do shell script \"/bin/bash \" & quoted form of item 1 of argv & \" \" & quoted form of item 2 of argv & \" \" & quoted form of item 3 of argv with prompt \"덮개를 닫아도 잠들지 않게 하는 도우미를 설치합니다.\" with administrator privileges",
            "-e",
            "end run",
        ])
        .arg(&script)
        .arg(uid)
        .arg(&helper)
        .output()?;
    if out.status.success() {
        return Ok(true);
    }
    let why = String::from_utf8_lossy(&out.stderr);
    if why.contains("(-128)") {
        return Ok(false);
    }
    Err(io::Error::other(why.trim().to_string()))
}
