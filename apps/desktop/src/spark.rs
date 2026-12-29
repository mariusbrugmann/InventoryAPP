//! The window icon: the bare four-point spark in the user's accent, on transparency.
//! Same geometry as `assets/spark.svg`.

use tauri::image::Image;
use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode, Transform};

const SIZE: u32 = 64;

pub fn icon(accent: &str) -> Option<Image<'static>> {
    let rgb = u32::from_str_radix(accent.strip_prefix('#')?, 16).ok()?;
    let [_, r, g, b] = rgb.to_be_bytes();
    let shade = |toward: f32, t: f32| {
        let m = |c: u8| (c as f32 + (toward - c as f32) * t).round() as u8;
        Color::from_rgba8(m(r), m(g), m(b), 255)
    };

    let mut path = PathBuilder::new();
    path.move_to(128.0, 8.0);
    path.quad_to(152.0, 104.0, 248.0, 128.0);
    path.quad_to(152.0, 152.0, 128.0, 248.0);
    path.quad_to(104.0, 152.0, 8.0, 128.0);
    path.quad_to(104.0, 104.0, 128.0, 8.0);
    path.close();

    let paint = Paint {
        shader: LinearGradient::new(
            Point::from_xy(8.0, 8.0),
            Point::from_xy(248.0, 248.0),
            vec![GradientStop::new(0.0, shade(255.0, 0.15)), GradientStop::new(1.0, shade(0.0, 0.2))],
            SpreadMode::Pad,
            Transform::identity(),
        )?,
        anti_alias: true,
        ..Paint::default()
    };
    let mut pixmap = Pixmap::new(SIZE, SIZE)?;
    let scale = SIZE as f32 / 256.0;
    pixmap.fill_path(&path.finish()?, &paint, FillRule::Winding, Transform::from_scale(scale, scale), None);
    let rgba = pixmap.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Some(Image::new_owned(rgba.collect(), SIZE, SIZE))
}

#[cfg(test)]
mod tests {
    #[test]
    fn corners_are_transparent_and_centre_is_not() {
        let icon = super::icon("#ffb900").unwrap();
        let alpha = |x: usize, y: usize| icon.rgba()[(y * 64 + x) * 4 + 3];
        assert_eq!([alpha(0, 0), alpha(63, 0), alpha(0, 63), alpha(63, 63)], [0; 4]);
        assert_eq!(alpha(32, 32), 255);
        assert!(super::icon("nonsense").is_none());
    }
}
