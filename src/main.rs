//! dontsleep 메뉴 막대 앱.

#[cfg(target_os = "macos")]
mod app;

#[cfg(target_os = "macos")]
fn main() {
    if let Err(e) = app::run() {
        eprintln!("dontsleep: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("아직 macOS만 지원합니다");
    std::process::exit(1);
}
