#![deny(unsafe_code)]

mod gauge;
mod macos_runloop;
mod notify;
mod state;
mod view;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use chrono::Utc;
use token_monitor_core::{
    AppConfig, DashboardController, DashboardSummary, RefreshReason, default_app_data_dir,
};
use rune::{
    App, AppHandle, AppSpec, Key, KeyEvent, MacWindowOptions, Tray, TrayEvent, TrayItem, TraySpec,
    Tx, WindowOptions,
};

use crate::notify::{build_tray_icon, send_alert_notification};
use crate::state::{AppCommand, UiState};

const POPOVER_W: f32 = 380.0;
const POPOVER_H: f32 = 650.0;
/// `NSStatusWindowLevel` so the popover stays above ordinary and floating windows like native menu bar panels.
const MACOS_STATUS_WINDOW_LEVEL: isize = 25;
/// Ignore transient blur bounce right after opening (e.g. NSMenu teardown or status-item mouseUp).
const OPEN_BLUR_GRACE: Duration = Duration::from_millis(200);

fn main() {
    macos_runloop::ensure_plain_macos_launch();

    let args: Vec<String> = std::env::args().collect();
    let headless = args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--snap"
                | "--tree"
                | "--script"
                | "--list-scenes"
                | "--list-windows"
                | "--trace"
                | "--strip"
                | "--video"
                | "--html"
                | "--desktop"
        )
    });
    let start_open = args.iter().any(|a| a == "--open");

    let data_dir = default_app_data_dir();
    let mut controller = DashboardController::open(&data_dir).ok();
    if args.iter().any(|a| a == "--probe") {
        match controller.as_mut() {
            Some(ctrl) => match ctrl.refresh(RefreshReason::Manual, Utc::now()) {
                Ok((summary, _)) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&summary).unwrap_or_default()
                    );
                }
                Err(err) => {
                    eprintln!("probe failed: {err}");
                    std::process::exit(1);
                }
            },
            None => {
                eprintln!("failed to open store at {}", data_dir.display());
                std::process::exit(1);
            }
        }
        return;
    }
    let initial_config = controller
        .as_ref()
        .map(|c| c.config().clone())
        .unwrap_or_else(AppConfig::default);

    let (cmd_tx, cmd_rx) = mpsc::channel::<AppCommand>();
    let ui_tx = if headless { None } else { Some(cmd_tx.clone()) };
    let init_cfg = initial_config.clone();

    let spec = AppSpec::<UiState> {
        scenes: &[
            ("dark", |s| s.apply_demo_scene(true, false, false)),
            ("light", |s| s.apply_demo_scene(false, false, false)),
            ("warning", |s| s.apply_demo_scene(true, true, false)),
            ("calibrate", |s| s.apply_demo_scene(true, false, true)),
        ],
        on_key: Some(on_key),
        ..AppSpec::new(
            "Token Monitor",
            (POPOVER_W, POPOVER_H),
            default_init,
            view::view,
        )
    };

    let mut app = App::new(spec)
        .init(move || UiState::new(&init_cfg, ui_tx.clone()))
        .keep_running()
        .release_gpu_when_closed()
        .window_options(WindowOptions {
            min_size: Some((POPOVER_W, 480.0)),
            max_size: Some((POPOVER_W, POPOVER_H)),
            resizable: false,
            borderless: true,
            always_on_top: true,
            transparent: true,
            ..Default::default()
        })
        .macos_window(
            MacWindowOptions::default()
                .nonactivating_panel(true)
                .level(MACOS_STATUS_WINDOW_LEVEL)
                .corner_radius(14.0),
        )
        .on_focus(|s, focused, tx| {
            if focused {
                set_tray_popover_state(s, true);
            } else {
                let in_open_grace = s
                    .opened_at
                    .is_some_and(|opened| opened.elapsed() < OPEN_BLUR_GRACE);
                if !in_open_grace {
                    tx.close_window();
                }
            }
        })
        .on_close(|s, _| {
            s.opened_at = None;
            set_tray_popover_state(s, false);
        });

    if !headless {
        app = app.accessory();
        if !start_open {
            app = app.windowless();
        }
    }

    let handle = app.handle();

    if !headless {
        // Defer `Tray::new` to the first main-thread `handle.update` inside the event loop so
        // AppKit's `NSApplication` / WindowServer connection is initialized before `NSStatusBar`.
        let tray_app = handle.clone();
        let tray_cmd_tx = cmd_tx.clone();
        handle.update(move |s, _| {
            let tray_spec = TraySpec::new(
                "com.listenergao.token-monitor",
                "Token Monitor",
                build_tray_icon(s.summary.headline_percent, s.summary.severity),
            )
            .tooltip("Token Monitor · 点击展开明细")
            .menu(build_tray_menu(start_open));

            let weak_tray = Arc::downgrade(&s.tray);
            let tray_highlighted = Arc::clone(&s.tray_highlighted);
            match Tray::new(tray_spec, move |event| match event {
                TrayEvent::Activate { .. } => {
                    toggle_popover(&tray_app, &weak_tray, &tray_highlighted);
                }
                TrayEvent::Menu(id) => match id.as_str() {
                    "open" => set_popover_open(&tray_app, &weak_tray, &tray_highlighted, true),
                    "hide" => set_popover_open(&tray_app, &weak_tray, &tray_highlighted, false),
                    "refresh" => {
                        let _ = tray_cmd_tx.send(AppCommand::RefreshNow);
                    }
                    "quit" => tray_app.quit(),
                    _ => {}
                },
                _ => {}
            }) {
                Ok(tray) => {
                    tray.set_title(String::new());
                    tray.set_tooltip(s.summary.menu_bar_tooltip());
                    s.tray_highlighted.store(start_open, Ordering::Relaxed);
                    tray.set_highlighted(start_open);
                    let _ = s.tray.set(tray);
                }
                Err(err) => {
                    eprintln!("token-monitor-app: tray unavailable: {err}");
                }
            }
        });

        // Background worker: initial live refresh, command processing, 1s countdown tick, 3s auto-refresh check.
        let worker_handle = handle.clone();
        std::thread::spawn(move || {
            if let Some(ctrl) = controller.as_mut() {
                // Fast local pass (<20ms) so Codex and cached data appear immediately.
                run_refresh(ctrl, RefreshReason::StartupFast, &worker_handle);
                // Follow up with live official CLI probe (`agy /usage`) without blocking UI.
                worker_handle.update(|s, _| {
                    s.is_refreshing = true;
                });
                run_refresh(ctrl, RefreshReason::Startup, &worker_handle);
            }

            loop {
                match cmd_rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(cmd) => {
                        if let Some(ctrl) = controller.as_mut() {
                            handle_command(ctrl, cmd, &worker_handle);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        let now = Utc::now();
                        // Only tick countdown UI when the popover is actually visible so idling
                        // in the menu bar does not wake the main event loop every second.
                        if worker_handle.is_visible() {
                            worker_handle.update(move |s, _| {
                                s.now = now;
                            });
                        }
                        if let Some(ctrl) = controller.as_mut()
                            && let Some(reason) = ctrl.should_auto_refresh(now)
                        {
                            run_refresh(ctrl, reason, &worker_handle);
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    }

    app.run();
}

fn default_init() -> UiState {
    UiState::new(&AppConfig::default(), None)
}

fn set_tray_popover_state(s: &UiState, visible: bool) {
    s.tray_highlighted.store(visible, Ordering::Relaxed);
    if let Some(tray) = s.tray.get() {
        tray.set_highlighted(visible);
        tray.set_menu(build_tray_menu(visible));
    }
}

fn on_key(s: &mut UiState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Escape => tx.close_window(),
        Key::Command('q') => tx.quit(),
        Key::Command('w') => tx.close_window(),
        Key::Command('r') => {
            s.is_refreshing = true;
            s.send(AppCommand::RefreshNow);
        }
        _ => return false,
    }
    true
}

fn toggle_popover(
    handle: &AppHandle<UiState>,
    weak_tray: &Weak<OnceLock<Tray>>,
    desired_highlight: &Arc<AtomicBool>,
) {
    let opening = !handle.is_visible();
    set_popover_open(handle, weak_tray, desired_highlight, opening);
}

fn set_popover_open(
    handle: &AppHandle<UiState>,
    weak_tray: &Weak<OnceLock<Tray>>,
    desired_highlight: &Arc<AtomicBool>,
    opening: bool,
) {
    desired_highlight.store(opening, Ordering::Relaxed);
    if let Some(slot) = weak_tray.upgrade()
        && let Some(tray) = slot.get()
    {
        tray.set_highlighted(opening);
    }
    if opening {
        // AppKit's `NSButtonCell` clears pressed highlight as `mouseUp` tracking exits, before
        // `dispatch_async(main_queue)` runs. Re-apply at `kCFRunLoopBeforeWaiting` (order -1)
        // so CoreAnimation never commits an unhighlighted frame.
        let weak_tray_flush = weak_tray.clone();
        let desired_flush = Arc::clone(desired_highlight);
        macos_runloop::run_before_next_commit(move || {
            if desired_flush.load(Ordering::Relaxed)
                && let Some(slot) = weak_tray_flush.upgrade()
                && let Some(tray) = slot.get()
            {
                tray.set_highlighted(true);
            }
        });
    }
    let app = handle.clone();
    handle.update(move |s, tx| {
        s.tray_highlighted.store(opening, Ordering::Relaxed);
        if let Some(tray) = s.tray.get() {
            tray.set_highlighted(opening);
        }
        if !opening {
            s.opened_at = None;
            tx.close_window();
            return;
        }
        s.now = Utc::now();
        s.opened_at = Some(Instant::now());
        let tray_rect = s.tray.get().and_then(Tray::rect);
        let screens: Vec<DisplayBounds> = rune::displays()
            .into_iter()
            .map(|d| DisplayBounds {
                x: d.position.0,
                y: d.position.1,
                width: d.size.0 as i32,
                height: d.size.1 as i32,
                scale: d.scale,
                primary: d.primary,
            })
            .collect();
        let fallback_scale = f64::from(rune::primary_display_scale().unwrap_or(2.0));
        if let Some(pos) = compute_popover_position(tray_rect, &screens, fallback_scale) {
            app.set_position(pos);
        }
        app.open();
    });
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct DisplayBounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f64,
    primary: bool,
}

fn compute_popover_position(
    tray_rect: Option<[i32; 4]>,
    displays: &[DisplayBounds],
    fallback_scale: f64,
) -> Option<(i32, i32)> {
    let fallback_scale = if fallback_scale.is_finite() && fallback_scale > 0.0 {
        fallback_scale
    } else {
        2.0
    };

    if let Some([tx, ty, tw, th]) = tray_rect
        && tw > 0
        && th > 0
    {
        let center_x = tx + tw / 2;
        if let Some(screen) = displays
            .iter()
            .find(|d| d.width > 0 && center_x >= d.x && center_x < d.x + d.width)
        {
            let scale = if screen.scale.is_finite() && screen.scale > 0.0 {
                screen.scale
            } else {
                fallback_scale
            };
            let pop_w = (f64::from(POPOVER_W) * scale).round() as i32;
            let margin = (8.0 * scale).round() as i32;
            let min_x = screen.x + margin;
            let max_x = (screen.x + screen.width - pop_w - margin).max(min_x);
            let x = (center_x - pop_w / 2).clamp(min_x, max_x);
            let y = ty + th + (4.0 * scale).round() as i32;
            return Some((x, y));
        }

        // Before any window has opened (`displays` is empty), trust reasonable on-screen rects
        // while rejecting off-screen sentinel coords placed by menu-bar managers (e.g. -9434).
        if displays.is_empty() && (-4096..=16_384).contains(&tx) {
            let pop_w = (f64::from(POPOVER_W) * fallback_scale).round() as i32;
            let margin = (8.0 * fallback_scale).round() as i32;
            let x = (center_x - pop_w / 2).max(margin);
            let y = ty + th + (4.0 * fallback_scale).round() as i32;
            return Some((x, y));
        }
    }

    // Fallback: anchor neatly near the top-right corner of the primary display.
    let screen = displays.iter().find(|d| d.primary).or_else(|| displays.first())?;
    let scale = if screen.scale.is_finite() && screen.scale > 0.0 {
        screen.scale
    } else {
        fallback_scale
    };
    let pop_w = (f64::from(POPOVER_W) * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;
    let x = (screen.x + screen.width - pop_w - margin).max(screen.x + margin);
    let y = screen.y + (40.0 * scale).round() as i32;
    Some((x, y))
}

fn handle_command(ctrl: &mut DashboardController, cmd: AppCommand, handle: &AppHandle<UiState>) {
    let now = Utc::now();
    match cmd {
        AppCommand::RefreshNow => {
            run_refresh(ctrl, RefreshReason::Manual, handle);
        }
        AppCommand::ToggleNotifications => {
            let _ = ctrl.toggle_notifications();
        }
        AppCommand::SaveAntigravityCalibration(cal) => {
            if let Ok((summary, alerts)) = ctrl.upsert_calibration(cal, now) {
                publish_summary(summary, &alerts, handle);
            }
        }
    }
}

fn run_refresh(ctrl: &mut DashboardController, reason: RefreshReason, handle: &AppHandle<UiState>) {
    let now = Utc::now();
    match ctrl.refresh(reason, now) {
        Ok((summary, alerts)) => publish_summary(summary, &alerts, handle),
        Err(err) => {
            eprintln!("token-monitor-app: refresh failed: {err}");
            handle.update(|s, _| {
                s.is_refreshing = false;
            });
        }
    }
}

fn publish_summary(
    summary: DashboardSummary,
    alerts: &[token_monitor_core::AlertEvent],
    handle: &AppHandle<UiState>,
) {
    let now = Utc::now();
    handle.update(move |s, _| {
        if let Some(tray) = s.tray.get() {
            tray.set_title(String::new());
            let _ = tray.set_icon(build_tray_icon(summary.headline_percent, summary.severity));
            tray.set_tooltip(summary.menu_bar_tooltip());
        }
        s.summary = summary;
        s.now = now;
        s.is_refreshing = false;
    });

    for alert in alerts {
        send_alert_notification(alert);
    }
}

fn build_tray_menu(is_open: bool) -> Vec<TrayItem> {
    vec![
        if is_open {
            TrayItem::action("hide", "隐藏额度看板")
        } else {
            TrayItem::action("open", "打开额度看板")
        },
        TrayItem::action("refresh", "立即刷新"),
        TrayItem::Separator,
        TrayItem::action("quit", "退出 Token Monitor"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popover_position_centers_clamps_and_recovers_from_offscreen_tray_rect() {
        let primary = DisplayBounds {
            x: 0,
            y: 0,
            width: 3456,
            height: 2234,
            scale: 2.0,
            primary: true,
        };
        // Normal tray icon on 2× Retina display.
        let pos = compute_popover_position(Some([2128, 0, 76, 74]), &[primary], 2.0);
        assert_eq!(pos, Some((1786, 82)));

        // Tray icon near right edge clamps cleanly inside the display.
        let right_edge = compute_popover_position(Some([3360, 0, 76, 74]), &[primary], 2.0);
        assert_eq!(right_edge, Some((3456 - 760 - 16, 82)));

        // Off-screen tray icon pushed by a menu bar manager (e.g. -9434) falls back to top-right.
        let offscreen = compute_popover_position(Some([-18868, 0, 76, 74]), &[primary], 2.0);
        assert_eq!(offscreen, Some((3456 - 760 - 24, 80)));

        // Off-screen tray icon before displays are populated rejects bogus negative coordinates.
        assert_eq!(
            compute_popover_position(Some([-18868, 0, 76, 74]), &[], 2.0),
            None
        );
    }
}
