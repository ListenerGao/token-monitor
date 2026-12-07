#![deny(unsafe_code)]

mod gauge;
mod macos_runloop;
mod notify;
mod state;
mod view;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use chrono::Utc;
use token_monitor_core::{
    AggregationMode, AppConfig, DashboardController, DashboardSummary, RefreshReason,
    default_app_data_dir,
};
use rune::{
    App, AppHandle, AppSpec, Key, KeyEvent, MacWindowOptions, Tray, TrayEvent, TrayItem, TraySpec,
    Tx, WindowOptions,
};

use crate::notify::{build_tray_icon, send_alert_notification};
use crate::state::{AppCommand, UiState};

const POPOVER_W: f32 = 380.0;
const POPOVER_H: f32 = 650.0;

fn main() {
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
                .corner_radius(14.0),
        )
        .on_focus(|s, focused, tx| {
            if focused {
                set_tray_popover_state(s, true);
            } else {
                tx.close_window();
            }
        })
        .on_close(|s, _| set_tray_popover_state(s, false));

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
        let initial_mode = initial_config.aggregation_mode;
        handle.update(move |s, _| {
            let tray_spec = TraySpec::new(
                "com.listenergao.token-monitor",
                "Token Monitor",
                build_tray_icon(s.summary.headline_percent, s.summary.severity),
            )
            .tooltip("Token Monitor · 点击展开明细")
            .menu(build_tray_menu(initial_mode, start_open));

            let weak_tray = Arc::downgrade(&s.tray);
            let tray_highlighted = Arc::clone(&s.tray_highlighted);
            match Tray::new(tray_spec, move |event| match event {
                TrayEvent::Activate { .. } => {
                    toggle_popover(&tray_app, &weak_tray, &tray_highlighted);
                }
                TrayEvent::Menu(id) => match id.as_str() {
                    "toggle" => toggle_popover(&tray_app, &weak_tray, &tray_highlighted),
                    "refresh" => {
                        let _ = tray_cmd_tx.send(AppCommand::RefreshNow);
                    }
                    "mode_avg" => {
                        let _ = tray_cmd_tx
                            .send(AppCommand::SetAggregationMode(AggregationMode::Average));
                    }
                    "mode_min" => {
                        let _ = tray_cmd_tx
                            .send(AppCommand::SetAggregationMode(AggregationMode::Minimum));
                    }
                    "quit" => tray_app.quit(),
                    _ => {}
                },
                _ => {}
            }) {
                Ok(tray) => {
                    let title = s.summary.menu_bar_title();
                    tray.set_title(title.clone());
                    tray.set_tooltip(format!(
                        "Token Monitor · {} {}",
                        s.summary.aggregation_mode.label(),
                        title
                    ));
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
                        worker_handle.update(move |s, _| {
                            s.now = now;
                        });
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
        tray.set_menu(build_tray_menu(s.summary.aggregation_mode, visible));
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
        let opening = !app.is_visible();
        s.tray_highlighted.store(opening, Ordering::Relaxed);
        if let Some(tray) = s.tray.get() {
            tray.set_highlighted(opening);
        }
        if !opening {
            tx.close_window();
            return;
        }
        if let Some([tx, ty, tw, th]) = s.tray.get().and_then(Tray::rect) {
            // `tray.rect()` is in physical pixels; assume 2× Retina when centering popover cleanly.
            let est_width_px = (POPOVER_W * 2.0) as i32;
            let x = (tx + tw / 2 - est_width_px / 2).max(16);
            let y = ty + th + 8;
            app.set_position((x, y));
        }
        app.open();
    });
}

fn handle_command(ctrl: &mut DashboardController, cmd: AppCommand, handle: &AppHandle<UiState>) {
    let now = Utc::now();
    match cmd {
        AppCommand::RefreshNow => {
            run_refresh(ctrl, RefreshReason::Manual, handle);
        }
        AppCommand::SetAggregationMode(mode) => {
            if let Ok((summary, alerts)) = ctrl.set_aggregation_mode(mode, now) {
                publish_summary(summary, &alerts, handle);
            }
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
    let app = handle.clone();
    handle.update(move |s, _| {
        if let Some(tray) = s.tray.get() {
            let title = summary.menu_bar_title();
            tray.set_title(title.clone());
            let _ = tray.set_icon(build_tray_icon(summary.headline_percent, summary.severity));
            tray.set_tooltip(format!(
                "Token Monitor · {} {}",
                summary.aggregation_mode.label(),
                title
            ));
            if s.summary.aggregation_mode != summary.aggregation_mode {
                tray.set_menu(build_tray_menu(summary.aggregation_mode, app.is_visible()));
            }
        }
        s.summary = summary;
        s.now = now;
        s.is_refreshing = false;
    });

    for alert in alerts {
        send_alert_notification(alert);
    }
}

fn build_tray_menu(mode: AggregationMode, is_open: bool) -> Vec<TrayItem> {
    vec![
        TrayItem::action(
            "toggle",
            if is_open {
                "隐藏额度看板"
            } else {
                "打开额度看板"
            },
        ),
        TrayItem::action("refresh", "立即刷新"),
        TrayItem::Separator,
        TrayItem::check(
            "mode_avg",
            "菜单栏：各模型平均剩余 %",
            mode == AggregationMode::Average,
        ),
        TrayItem::check(
            "mode_min",
            "菜单栏：最紧张模型最低剩余 %",
            mode == AggregationMode::Minimum,
        ),
        TrayItem::Separator,
        TrayItem::action("quit", "退出 Token Monitor"),
    ]
}
