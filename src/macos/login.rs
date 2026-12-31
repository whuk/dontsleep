//! 로그인 시 자동 실행. `~/Library/LaunchAgents`에 plist를 두거나 지운다.

use std::io;
use std::path::{Path, PathBuf};

const LABEL: &str = "com.dontsleep.app";

pub fn set_enabled(dir: &Path, exe: &Path, on: bool) -> io::Result<()> {
    if on {
        std::fs::create_dir_all(dir)?;
        return std::fs::write(plist_path(dir), plist(exe));
    }
    match std::fs::remove_file(plist_path(dir)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn is_enabled(dir: &Path) -> bool {
    plist_path(dir).exists()
}

fn plist_path(dir: &Path) -> PathBuf {
    dir.join(format!("{LABEL}.plist"))
}

fn plist(exe: &Path) -> String {
    let exe = exe.to_string_lossy();
    let exe = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("LaunchAgents");
        let exe = Path::new("/Applications/A & B.app/Contents/MacOS/dontsleep");
        assert!(!is_enabled(&dir));

        set_enabled(&dir, exe, true).unwrap();
        assert!(is_enabled(&dir));
        let file = dir.join("com.dontsleep.app.plist");
        let read = |key: &str| {
            let out = std::process::Command::new("/usr/bin/plutil")
                .args(["-extract", key, "raw", "-o", "-"])
                .arg(&file)
                .output()
                .unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        assert_eq!(read("ProgramArguments.0"), exe.to_str().unwrap());
        assert_eq!(read("RunAtLoad"), "true");

        set_enabled(&dir, exe, false).unwrap();
        assert!(!is_enabled(&dir));
        set_enabled(&dir, exe, false).unwrap(); // 두 번 꺼도 괜찮다
    }
}
