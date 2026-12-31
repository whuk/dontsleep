//! 지금 읽히는 상태를 출력한다: cargo run --example sensors

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    println!("{:?}", dontsleep::macos::sensors::read()?);
    println!(
        "외부 모니터: {}",
        dontsleep::macos::sensors::has_external_display()
    );
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macOS 전용 예제입니다");
}
