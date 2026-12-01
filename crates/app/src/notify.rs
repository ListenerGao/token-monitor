use std::f32::consts::{FRAC_PI_2, TAU};
use std::process::Command;

use model_quota_core::{AlertEvent, QuotaSeverity};
use rune::TrayIcon;

/// Renders a 44×44 (2× for 22 pt macOS menu bar) circular gauge icon.
///
/// Normal state uses a macOS template image so AppKit tints it automatically for light/dark menu bars.
/// Warning and Critical states render an amber or red gauge ring for instant visual contrast.
pub fn build_tray_icon(remaining_percent: Option<f64>, severity: QuotaSeverity) -> TrayIcon {
    const SIZE: u32 = 44;
    let center = (SIZE as f32 - 1.0) * 0.5;
    let outer_r = 14.5_f32;
    let thickness = 3.2_f32;
    let mid_r = outer_r - thickness * 0.5;
    let half_t = thickness * 0.5;

    let frac = remaining_percent
        .map(|p| (p as f32 / 100.0).clamp(0.0, 1.0))
        .unwrap_or(0.0);

    let (rgb, is_template) = match severity {
        QuotaSeverity::Critical => ([239_u8, 68, 68], false),
        QuotaSeverity::Warning => ([245_u8, 158, 11], false),
        QuotaSeverity::Normal | QuotaSeverity::Unknown => ([240_u8, 240, 240], true),
    };

    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();

            // Anti-aliased ring mask.
            let ring_cov = (half_t + 0.75 - (dist - mid_r).abs()).clamp(0.0, 1.0);
            if ring_cov <= 0.0 {
                continue;
            }

            // Clockwise angle starting from 12 o'clock (0.0..=1.0).
            let angle = (dy.atan2(dx) + FRAC_PI_2).rem_euclid(TAU) / TAU;
            let active = remaining_percent.is_some() && angle <= frac;
            let strength = if active {
                1.0
            } else if remaining_percent.is_some() {
                0.28
            } else {
                0.55
            };

            let alpha = (ring_cov * strength * 255.0).round() as u8;
            let idx = ((y * SIZE + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], alpha]);
        }
    }

    TrayIcon::rgba(SIZE, SIZE, pixels).template(is_template)
}

/// Sends a lightweight native macOS notification when a provider crosses a low-quota threshold.
pub fn send_alert_notification(alert: &AlertEvent) {
    #[cfg(target_os = "macos")]
    {
        let level = match alert.severity {
            QuotaSeverity::Critical => "额度告急",
            QuotaSeverity::Warning => "低额度预警",
            _ => "额度提醒",
        };
        let title = format!("QuotaPulse · {level}");
        let body = format!(
            "{} 当前仅剩 {:.0}%，建议关注重置倒计时或切换模型",
            alert.display_name,
            alert.remaining_percent.clamp(0.0, 100.0)
        );
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            escape_applescript(&body),
            escape_applescript(&title),
        );
        let _ = Command::new("osascript").arg("-e").arg(script).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = alert;
    }
}

#[cfg(target_os = "macos")]
fn escape_applescript(input: &str) -> String {
    input.replace('\\', "\\\\").replace('"', "\\\"")
}
