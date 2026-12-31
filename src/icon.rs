//! 조개 아이콘. 채워지면 켜짐, 윤곽선만 있으면 꺼짐.

use tiny_skia::{
    BlendMode, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

/// 아이콘을 그리는 좌표계의 한 변.
const UNIT: f32 = 44.0;
/// 부챗살이 모이는 점과 껍데기 반지름.
const CENTER: (f32, f32) = (22.0, 28.0);
const RADIUS: f32 = 18.0;
const LOBES: usize = 4;

/// 검정과 투명도만 쓰는 RGBA 이미지.
pub fn shell(filled: bool, size: u32) -> Vec<u8> {
    let mut pixmap = Pixmap::new(size, size).expect("아이콘 크기는 0보다 커야 한다");
    let scale = Transform::from_scale(size as f32 / UNIT, size as f32 / UNIT);
    let mut paint = Paint::default();
    paint.set_color_rgba8(0, 0, 0, 255);
    paint.anti_alias = true;
    let stroke = Stroke {
        width: 2.6,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };

    pixmap.stroke_path(&outline(), &paint, &stroke, scale, None);
    if filled {
        pixmap.fill_path(&outline(), &paint, FillRule::Winding, scale, None);
        paint.blend_mode = BlendMode::Clear; // 골을 투명하게 뚫는다
        pixmap.stroke_path(&ribs(), &paint, &stroke, scale, None);
    }
    pixmap.take()
}

/// 껍데기 가장자리의 각도. 0은 왼쪽 끝, `LOBES`는 오른쪽 끝.
fn point(step: f32, radius: f32) -> (f32, f32) {
    let angle = (165.0 - 150.0 * step / LOBES as f32).to_radians();
    (
        CENTER.0 + radius * angle.cos(),
        CENTER.1 - radius * angle.sin(),
    )
}

fn outline() -> Path {
    let mut path = PathBuilder::new();
    let (x, y) = point(0.0, RADIUS);
    path.move_to(x, y);
    for lobe in 0..LOBES {
        let (cx, cy) = point(lobe as f32 + 0.5, RADIUS * 1.3);
        let (x, y) = point(lobe as f32 + 1.0, RADIUS);
        path.quad_to(cx, cy, x, y);
    }
    path.line_to(28.0, 37.0);
    path.line_to(16.0, 37.0);
    path.close();
    path.finish().expect("고정된 모양")
}

fn ribs() -> Path {
    let mut path = PathBuilder::new();
    for rib in 1..LOBES {
        let (x, y) = point(rib as f32, 2.0);
        path.move_to(x, y);
        let (x, y) = point(rib as f32, RADIUS - 4.0);
        path.line_to(x, y);
    }
    path.finish().expect("고정된 모양")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink(rgba: &[u8]) -> u64 {
        rgba.chunks(4).map(|px| px[3] as u64).sum()
    }

    #[test]
    fn icon_size() {
        assert_eq!(shell(true, 44).len(), 44 * 44 * 4);
    }

    #[test]
    fn filled_has_more_ink() {
        assert!(ink(&shell(true, 44)) > 2 * ink(&shell(false, 44)));
    }

    #[test]
    fn only_black_and_alpha() {
        for filled in [true, false] {
            assert!(shell(filled, 44).chunks(4).all(|px| px[..3] == [0, 0, 0]));
        }
    }

    #[test]
    fn edges_are_not_clipped() {
        let size = 44;
        let rgba = shell(true, size);
        let alpha = |x: u32, y: u32| rgba[((y * size + x) * 4 + 3) as usize];
        for i in 0..size {
            assert_eq!(
                [
                    alpha(i, 0),
                    alpha(i, size - 1),
                    alpha(0, i),
                    alpha(size - 1, i)
                ],
                [0; 4]
            );
        }
    }
}
