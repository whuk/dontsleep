//! 아이콘을 PNG로 저장한다: cargo run --example icon -- 폴더 [크기]

use std::path::PathBuf;

use tiny_skia::{IntSize, Pixmap};

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("저장할 폴더를 넣어 주세요"));
    let size = args
        .next()
        .map_or(44, |s| s.parse().expect("크기는 숫자여야 합니다"));
    for (name, filled) in [("on", true), ("off", false)] {
        let rgba = dontsleep::icon::shell(filled, size);
        let pixmap = Pixmap::from_vec(rgba, IntSize::from_wh(size, size).unwrap()).unwrap();
        pixmap.save_png(dir.join(format!("{name}.png"))).unwrap();
    }
}
