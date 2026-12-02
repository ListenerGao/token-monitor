//! The same dial is used at menu-bar and dashboard sizes.
use std::f32::consts::{PI, TAU};

pub fn render(
    size: u32,
    percent: Option<f64>,
    ink: [u8; 3],
    needle: [u8; 3],
    track_alpha: f32,
) -> Vec<u8> {
    let scale = size as f32;
    let radius = scale * 0.355;
    let stroke = scale * 0.061;
    let start = PI * 0.76;
    let sweep = TAU - 2.0 * (start - PI * 0.5);
    let fraction = percent
        .filter(|v| v.is_finite())
        .map(|v| (v / 100.0).clamp(0.0, 1.0) as f32);
    let end = sweep * fraction.unwrap_or_default();
    let (ny, nx) = (start + end).sin_cos();
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - scale * 0.5;
            let dy = y as f32 + 0.5 - scale * 0.55;
            let angle = (dy.atan2(dx) - start).rem_euclid(TAU);
            let dist = dx.hypot(dy);
            // Distance to the circular stroke or the nearest round cap in the open sector.
            let arc = |span: f32| {
                let distance = if angle <= span {
                    (dist - radius).abs()
                } else {
                    let endpoint = if angle - span < TAU - angle {
                        start + span
                    } else {
                        start
                    };
                    (dx - radius * endpoint.cos()).hypot(dy - radius * endpoint.sin())
                };
                (stroke + 0.5 - distance).clamp(0.0, 1.0)
            };
            let mut alpha = arc(sweep) * track_alpha;
            if fraction.is_some() && end > 0.0 {
                alpha = alpha.max(arc(end));
            }
            // A tapered hand leaves a clear gap between its tip and the scale.
            let reach = scale * 0.235;
            let along = (dx * nx + dy * ny).clamp(0.0, reach);
            let width = scale * (0.073 - 0.052 * along / reach);
            let hand = if fraction.is_some() {
                (width + 0.5 - (dx - nx * along).hypot(dy - ny * along)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let color = if hand > alpha { needle } else { ink };
            rgba.extend_from_slice(&[
                color[0],
                color[1],
                color[2],
                (alpha.max(hand) * 255.0).round() as u8,
            ]);
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn dial_distinguishes_missing_and_empty_readings_and_clamps_limits() {
        let dial = |value| render(44, value, [115, 239, 201], [244, 255, 251], 0.3);
        let missing = dial(None);
        let zero = dial(Some(0.0));
        let full = dial(Some(100.0));
        let center_alpha = (24 * 44 + 22) * 4 + 3;
        assert_eq!(missing[center_alpha], 0);
        assert_eq!(zero[center_alpha], 255);
        assert_ne!(zero, full);
        assert_eq!(dial(Some(-1.0)), zero);
        assert_eq!(dial(Some(101.0)), full);
        assert_eq!(dial(Some(f64::NAN)), missing);
    }
}
