//! SF-inspired open dial rendered directly into crisp 2× RGBA pixels for the macOS menu bar.
use std::f32::consts::{PI, TAU};

pub fn render(
    size: u32,
    percent: Option<f64>,
    ink: [u8; 3],
    needle: [u8; 3],
    track_alpha: f32,
) -> Vec<u8> {
    let scale = size as f32;
    // ~16 pt optical diameter inside a 22 pt macOS status bar canvas (Apple HIG).
    let radius = scale * 0.320;
    let stroke = scale * 0.044;
    let start = PI * 0.78;
    let sweep = TAU - 2.0 * (start - PI * 0.5);
    let fraction = percent
        .filter(|v| v.is_finite())
        .map(|v| (v / 100.0).clamp(0.0, 1.0) as f32);
    let end = sweep * fraction.unwrap_or_default();
    let (ny, nx) = (start + end).sin_cos();

    let tip_reach = scale * 0.210;
    let needle_half_w = scale * 0.034;
    let hub_radius = scale * 0.072;

    let mut rgba = Vec::with_capacity((size * size * 4) as usize);

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - scale * 0.5;
            let dy = y as f32 + 0.5 - scale * 0.532;
            let angle = (dy.atan2(dx) - start).rem_euclid(TAU);
            let dist = dx.hypot(dy);

            // Distance to the circular arc or its nearest round cap.
            let arc = |span: f32, half_width: f32| {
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
                (half_width + 0.5 - distance).clamp(0.0, 1.0)
            };

            let mut alpha = arc(sweep, stroke * 0.96) * track_alpha;
            if fraction.is_some() && end > 0.0 {
                alpha = alpha.max(arc(end, stroke));
            }

            // Crisp uniform-width rounded needle anchored by a circular pivot hub.
            let hand = if fraction.is_some() {
                let along = (dx * nx + dy * ny).clamp(0.0, tip_reach);
                let seg_dist = (dx - nx * along).hypot(dy - ny * along);
                let shaft = (needle_half_w + 0.5 - seg_dist).clamp(0.0, 1.0);
                let hub = (hub_radius + 0.5 - dist).clamp(0.0, 1.0);
                shaft.max(hub)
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
        let dial = |value| render(44, value, [115, 239, 201], [244, 255, 251], 0.28);
        let missing = dial(None);
        let zero = dial(Some(0.0));
        let full = dial(Some(100.0));
        let center_alpha = (23 * 44 + 22) * 4 + 3;
        assert_eq!(missing[center_alpha], 0);
        assert_eq!(zero[center_alpha], 255);
        assert_ne!(zero, full);
        assert_eq!(dial(Some(-1.0)), zero);
        assert_eq!(dial(Some(101.0)), full);
        assert_eq!(dial(Some(f64::NAN)), missing);
    }
}
