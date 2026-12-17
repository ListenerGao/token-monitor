use std::process::Command;

use token_monitor_core::{AlertEvent, QuotaSeverity};
use rune::TrayIcon;

/// Renders a 44×44 (2× for 22 pt macOS menu bar) open dial icon.
///
/// The filled arc and needle reflect peak *used* percentage (`100 - remaining_percent`), matching
/// the popover's used-fill quota bars: clockwise fill grows with usage from 0% to 100%.
/// Normal state uses a macOS template image so AppKit tints it automatically for light/dark menu bars.
/// Warning and Critical states render an amber or red gauge ring for instant visual contrast.
pub fn build_tray_icon(remaining_percent: Option<f64>, severity: QuotaSeverity) -> TrayIcon {
    const SIZE: u32 = 44;
    let (rgb, is_template) = match severity {
        QuotaSeverity::Critical => ([239_u8, 68, 68], false),
        QuotaSeverity::Warning => ([245_u8, 158, 11], false),
        QuotaSeverity::Normal | QuotaSeverity::Unknown => ([240_u8, 240, 240], true),
    };

    let used_percent = tray_used_percent(remaining_percent);
    let track_alpha = if used_percent.is_some() { 0.36 } else { 0.65 };
    let pixels = crate::gauge::render(SIZE, used_percent, rgb, rgb, track_alpha);
    TrayIcon::rgba(SIZE, SIZE, pixels).template(is_template)
}

fn tray_used_percent(remaining_percent: Option<f64>) -> Option<f64> {
    remaining_percent
        .filter(|v| v.is_finite())
        .map(|v| (100.0 - v.clamp(0.0, 100.0)).clamp(0.0, 100.0))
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
        let title = format!("Token Monitor · {level}");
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

#[cfg(test)]
mod tests {
    use super::tray_used_percent;

    #[test]
    fn tray_used_percent_inverts_remaining_and_filters_invalid_values() {
        assert_eq!(tray_used_percent(None), None);
        assert_eq!(tray_used_percent(Some(f64::NAN)), None);
        assert_eq!(tray_used_percent(Some(f64::INFINITY)), None);
        assert_eq!(tray_used_percent(Some(100.0)), Some(0.0));
        assert_eq!(tray_used_percent(Some(63.0)), Some(37.0));
        assert_eq!(tray_used_percent(Some(0.0)), Some(100.0));
        assert_eq!(tray_used_percent(Some(-5.0)), Some(100.0));
        assert_eq!(tray_used_percent(Some(120.0)), Some(0.0));
    }
}
