use chrono::Local;
use model_quota_core::{
    AggregationMode, DataSourceKind, ProviderQuota, QuotaSeverity, QuotaWindow, format_countdown,
    format_tokens,
};
use rune::tok::{TextStyle, motion, radius, space};
use rune::{
    Color, Cx, El, ScrollSpec, SystemMaterial, TextEdit, Tx, col, el, oklch, row, text, text_input,
};

use crate::state::{ActiveTab, AppCommand, UiState};

const FONT_HEADLINE: TextStyle = TextStyle::new(28.0, 700.0).features("'tnum' 1");
const FONT_TITLE: TextStyle = TextStyle::new(14.5, 600.0);
const FONT_LABEL: TextStyle = TextStyle::new(13.0, 500.0);
const FONT_BODY: TextStyle = TextStyle::new(12.5, 400.0);
const FONT_CAPTION: TextStyle = TextStyle::new(11.5, 400.0).features("'tnum' 1");
const FONT_BADGE: TextStyle = TextStyle::new(10.5, 500.0);

struct Palette {
    surface: Color,
    card: Color,
    card_border: Color,
    subtle_bg: Color,
    text: Color,
    text_secondary: Color,
    text_muted: Color,
    bar_track: Color,
    green: Color,
    amber: Color,
    red: Color,
    accent: Color,
    accent_bg: Color,
    badge_live_bg: Color,
    badge_cal_bg: Color,
    hover: Color,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            surface: oklch(0.18, 0.008, 260.0),
            card: oklch(0.225, 0.01, 260.0),
            card_border: oklch(0.30, 0.012, 260.0),
            subtle_bg: oklch(0.26, 0.01, 260.0),
            text: oklch(0.95, 0.004, 260.0),
            text_secondary: oklch(0.75, 0.01, 260.0),
            text_muted: oklch(0.58, 0.01, 260.0),
            bar_track: oklch(0.29, 0.01, 260.0),
            green: oklch(0.73, 0.16, 152.0),
            amber: oklch(0.78, 0.16, 75.0),
            red: oklch(0.66, 0.21, 25.0),
            accent: oklch(0.72, 0.15, 250.0),
            accent_bg: oklch(0.28, 0.06, 250.0),
            badge_live_bg: oklch(0.27, 0.06, 152.0),
            badge_cal_bg: oklch(0.29, 0.06, 75.0),
            hover: oklch(0.31, 0.012, 260.0),
        }
    } else {
        Palette {
            surface: oklch(0.965, 0.004, 260.0),
            card: oklch(0.995, 0.002, 260.0),
            card_border: oklch(0.89, 0.008, 260.0),
            subtle_bg: oklch(0.93, 0.006, 260.0),
            text: oklch(0.18, 0.01, 260.0),
            text_secondary: oklch(0.42, 0.012, 260.0),
            text_muted: oklch(0.55, 0.01, 260.0),
            bar_track: oklch(0.90, 0.008, 260.0),
            green: oklch(0.56, 0.16, 152.0),
            amber: oklch(0.62, 0.16, 70.0),
            red: oklch(0.56, 0.21, 25.0),
            accent: oklch(0.52, 0.17, 252.0),
            accent_bg: oklch(0.92, 0.04, 252.0),
            badge_live_bg: oklch(0.92, 0.05, 152.0),
            badge_cal_bg: oklch(0.93, 0.05, 75.0),
            hover: oklch(0.89, 0.01, 260.0),
        }
    }
}

fn color_for_percent(pct: f64, p: &Palette) -> Color {
    if pct <= 5.0 {
        p.red
    } else if pct <= 20.0 {
        p.amber
    } else {
        p.green
    }
}

fn color_for_severity(sev: QuotaSeverity, p: &Palette) -> Color {
    match sev {
        QuotaSeverity::Critical => p.red,
        QuotaSeverity::Warning => p.amber,
        QuotaSeverity::Normal => p.green,
        QuotaSeverity::Unknown => p.text_muted,
    }
}

pub fn view(s: &UiState, cx: &mut Cx<UiState>) -> El {
    let dark = s.dark_override.unwrap_or_else(|| cx.system_dark());
    let p = palette(dark);

    let body = match s.active_tab {
        ActiveTab::Overview => overview_body(s, &p),
        ActiveTab::Settings => settings_body(s, &p),
    };

    col()
        .key("root")
        .w_full()
        .h_full()
        .min_h(0.0)
        .radius(14.0)
        .system_material(SystemMaterial::Popover)
        .fill(p.surface)
        .border(1.0, p.card_border)
        .child(header_bar(s, &p))
        .child(
            col()
                .key("scroll-host")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .px(16.0)
                .py(space::S3)
                .gap(space::S3)
                .child(body),
        )
        .child(footer_bar(s, &p))
}

fn header_bar(s: &UiState, p: &Palette) -> El {
    let headline = s.summary.menu_bar_title();
    let headline_color = color_for_severity(s.summary.severity, p);
    let mode_text = format!("{} ▾", s.summary.aggregation_mode.label());
    let tab_btn_label = match s.active_tab {
        ActiveTab::Overview => "校准 / 设置",
        ActiveTab::Settings => "返回看板",
    };

    col()
        .key("header")
        .w_full()
        .px(16.0)
        .pt(space::S3)
        .pb(space::S3)
        .gap(space::S2)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.card_border)
        .child(
            row()
                .key("header-top")
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    col()
                        .key("header-title-col")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text("QuotaPulse · 额度脉搏")
                                .key("app-title")
                                .font(FONT_CAPTION)
                                .color(p.text_secondary),
                        )
                        .child(
                            row()
                                .key("headline-row")
                                .center_y()
                                .gap(space::S2)
                                .child(
                                    text(headline)
                                        .key("headline-pct")
                                        .font(FONT_HEADLINE)
                                        .color(headline_color),
                                )
                                .child(
                                    row()
                                        .key("mode-pill")
                                        .role("button")
                                        .label("切换汇总口径")
                                        .h(22.0)
                                        .px(8.0)
                                        .center()
                                        .radius(11.0)
                                        .fill(p.subtle_bg)
                                        .hover(p.hover)
                                        .on_press(|s: &mut UiState| {
                                            let next = s.summary.aggregation_mode.toggle();
                                            s.summary.aggregation_mode = next;
                                            s.send(AppCommand::SetAggregationMode(next));
                                        })
                                        .child(
                                            text(mode_text)
                                                .font(FONT_BADGE)
                                                .color(p.text_secondary),
                                        ),
                                ),
                        ),
                )
                .child(
                    row()
                        .key("header-actions")
                        .center_y()
                        .gap(6.0)
                        .child(action_pill(
                            "btn-refresh",
                            if s.is_refreshing { "刷新中" } else { "刷新" },
                            p,
                            |s, _| {
                                s.is_refreshing = true;
                                s.send(AppCommand::RefreshNow);
                            },
                        ))
                        .child(action_pill("btn-tab", tab_btn_label, p, |s, _| {
                            s.feedback_banner = None;
                            s.active_tab = match s.active_tab {
                                ActiveTab::Overview => ActiveTab::Settings,
                                ActiveTab::Settings => ActiveTab::Overview,
                            };
                        })),
                ),
        )
}

fn overview_body(s: &UiState, p: &Palette) -> El {
    let mut stack = col().key("overview-list").w_full().gap(space::S3);

    if s.summary.providers.is_empty() {
        stack = stack.child(
            col()
                .key("empty-state")
                .w_full()
                .px(16.0)
                .py(16.0)
                .radius(radius::LG)
                .fill(p.card)
                .border(1.0, p.card_border)
                .gap(6.0)
                .child(
                    text("正在扫描本地模型会话...")
                        .font(FONT_LABEL)
                        .color(p.text),
                )
                .child(
                    text("将自动读取 Codex 与 Antigravity 的本地会话记录")
                        .font(FONT_CAPTION)
                        .color(p.text_secondary),
                ),
        );
        return stack;
    }

    for provider in &s.summary.providers {
        stack = stack.child(provider_card(provider, s, p));
    }

    let total_today_tokens: u64 = s.summary.providers.iter().map(|pr| pr.today_tokens).sum();
    let total_today_reqs: u64 = s.summary.providers.iter().map(|pr| pr.today_requests).sum();
    stack = stack.child(
        row()
            .key("review-hook-card")
            .w_full()
            .px(space::S3)
            .py(10.0)
            .radius(radius::MD)
            .fill(p.subtle_bg)
            .border(1.0, p.card_border)
            .center_y()
            .gap(space::S2)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("按天 / 按项目复盘（口子已预留）")
                            .font(FONT_CAPTION)
                            .color(p.text_secondary),
                    )
                    .child(
                        text(format!(
                            "今日已入库 {} 次请求 · {} tokens",
                            total_today_reqs,
                            format_tokens(total_today_tokens)
                        ))
                        .font(FONT_BADGE)
                        .color(p.text_muted),
                    ),
            )
            .child(text("SQLite 已同步").font(FONT_BADGE).color(p.accent)),
    );

    stack
}

fn provider_card(provider: &ProviderQuota, s: &UiState, p: &Palette) -> El {
    let badge_bg = match provider.source_kind {
        DataSourceKind::LiveLocalLog | DataSourceKind::LiveCli | DataSourceKind::LiveApi => {
            p.badge_live_bg
        }
        DataSourceKind::CalibratedTracked => p.badge_cal_bg,
        DataSourceKind::Offline => p.subtle_bg,
    };
    let badge_fg = match provider.source_kind {
        DataSourceKind::LiveLocalLog | DataSourceKind::LiveCli | DataSourceKind::LiveApi => p.green,
        DataSourceKind::CalibratedTracked => p.amber,
        DataSourceKind::Offline => p.text_muted,
    };

    let primary_text = provider
        .primary_remaining_percent
        .map(|v| format!("{:.0}%", v.clamp(0.0, 100.0).round()))
        .unwrap_or_else(|| "--%".to_string());
    let primary_color = provider
        .primary_remaining_percent
        .map(|v| color_for_percent(v, p))
        .unwrap_or(p.text_muted);

    let mut card = col()
        .key(format!("card-{}", provider.provider_id))
        .w_full()
        .px(space::S3)
        .py(space::S3)
        .radius(radius::LG)
        .fill(p.card)
        .border(1.0, p.card_border)
        .gap(10.0)
        .child(
            row()
                .key(format!("card-head-{}", provider.provider_id))
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .center_y()
                        .gap(6.0)
                        .child(
                            text(provider.display_name.clone())
                                .font(FONT_TITLE)
                                .color(p.text),
                        )
                        .child(
                            row()
                                .h(18.0)
                                .px(6.0)
                                .center()
                                .radius(9.0)
                                .fill(badge_bg)
                                .child(
                                    text(provider.source_kind.badge_label())
                                        .font(FONT_BADGE)
                                        .color(badge_fg),
                                ),
                        ),
                )
                .child(text(primary_text).font(FONT_TITLE).color(primary_color)),
        );

    if provider.windows.is_empty() {
        let note = provider
            .status_note
            .clone()
            .unwrap_or_else(|| "暂无可用额度数据".to_string());
        card = card.child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text(note)
                        .w_full()
                        .wrap()
                        .font(FONT_CAPTION)
                        .color(p.text_secondary),
                )
                .child(if provider.provider_id == "antigravity" {
                    row()
                        .key("cta-calibrate-agy")
                        .role("button")
                        .h(28.0)
                        .px(12.0)
                        .center()
                        .radius(radius::MD)
                        .fill(p.accent_bg)
                        .hover(p.hover)
                        .on_press(|s: &mut UiState| {
                            s.active_tab = ActiveTab::Settings;
                        })
                        .child(
                            text("立即校准 Antigravity 剩余与重置时间")
                                .font(FONT_CAPTION)
                                .color(p.accent),
                        )
                } else {
                    el().h(0.0)
                }),
        );
    } else {
        for win in &provider.windows {
            card = card.child(window_row(win, s, p));
        }
    }

    let models_str = if provider.active_models.is_empty() {
        provider
            .plan_label
            .clone()
            .unwrap_or_else(|| "订阅套餐".to_string())
    } else {
        let shown: Vec<&str> = provider
            .active_models
            .iter()
            .take(2)
            .map(String::as_str)
            .collect();
        if provider.active_models.len() > 2 {
            format!("{} +{}", shown.join(", "), provider.active_models.len() - 2)
        } else {
            shown.join(", ")
        }
    };

    card = card.child(
        row()
            .key(format!("card-meta-{}", provider.provider_id))
            .w_full()
            .pt(6.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], p.card_border)
            .center_y()
            .gap(6.0)
            .child(
                text(models_str)
                    .grow(1.0)
                    .truncate()
                    .font(FONT_BADGE)
                    .color(p.text_muted),
            )
            .child(
                text(format!(
                    "今日 {} 次 · {}",
                    provider.today_requests,
                    format_tokens(provider.today_tokens)
                ))
                .font(FONT_BADGE)
                .color(p.text_muted),
            ),
    );

    card
}

fn window_row(win: &QuotaWindow, s: &UiState, p: &Palette) -> El {
    let rem = win.remaining_percent.clamp(0.0, 100.0);
    let bar_color = color_for_percent(rem, p);
    let countdown = if win.reset_elapsed {
        "已重置".to_string()
    } else if win.resets_at.is_none() {
        "满额未使用".to_string()
    } else {
        format!("{} 后重置", format_countdown(win.resets_at, s.now))
    };

    let mut block = col()
        .key(format!("win-{}", win.id))
        .w_full()
        .gap(5.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(
                    text(win.label.clone())
                        .grow(1.0)
                        .truncate()
                        .font(FONT_CAPTION)
                        .color(p.text_secondary),
                )
                .child(
                    text(format!("剩 {:.0}%", rem.round()))
                        .font(FONT_CAPTION)
                        .color(bar_color),
                )
                .child(text("·").font(FONT_CAPTION).color(p.text_muted))
                .child(text(countdown).font(FONT_CAPTION).color(p.text_muted)),
        )
        .child(
            row()
                .key(format!("track-{}", win.id))
                .w_full()
                .h(7.0)
                .radius(4.0)
                .fill(p.bar_track)
                .child(
                    el().key(format!("fill-{}", win.id))
                        .h_full()
                        .w_frac((rem / 100.0) as f32)
                        .radius(4.0)
                        .fill(bar_color)
                        .motion(motion::SNAPPY),
                ),
        );

    if let Some(detail) = &win.detail {
        block = block.child(text(detail.clone()).font(FONT_BADGE).color(p.text_muted));
    }

    block
}

fn settings_body(s: &UiState, p: &Palette) -> El {
    let mut stack = col().key("settings-body").w_full().gap(space::S3);

    if let Some(msg) = &s.feedback_banner {
        stack = stack.child(
            row()
                .key("feedback-banner")
                .w_full()
                .px(space::S3)
                .py(8.0)
                .radius(radius::MD)
                .fill(p.accent_bg)
                .child(
                    text(msg.clone())
                        .w_full()
                        .wrap()
                        .font(FONT_CAPTION)
                        .color(p.accent),
                ),
        );
    }

    stack = stack.child(
        col()
            .key("cal-card")
            .w_full()
            .px(space::S3)
            .py(space::S3)
            .radius(radius::LG)
            .fill(p.card)
            .border(1.0, p.card_border)
            .gap(10.0)
            .child(
                text("Antigravity 手动校准")
                    .font(FONT_TITLE)
                    .color(p.text),
            )
            .child(
                text("默认自动读取 agy /usage 官方实时额度；若离线或暂不可用，可在此手动校准作为兜底。")
                    .w_full()
                    .wrap()
                    .font(FONT_BADGE)
                    .color(p.text_muted),
            )
            .child(
                col()
                    .gap(5.0)
                    .child(
                        text("当前剩余百分比 (%)")
                            .font(FONT_CAPTION)
                            .color(p.text_secondary),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(6.0)
                            .child(preset_rem_btn("100%", "100", p))
                            .child(preset_rem_btn("80%", "80", p))
                            .child(preset_rem_btn("60%", "60", p))
                            .child(preset_rem_btn("40%", "40", p))
                            .child(preset_rem_btn("20%", "20", p)),
                    )
                    .child(
                        el().key("rem-input-box")
                            .w_full()
                            .h(30.0)
                            .px(8.0)
                            .radius(radius::MD)
                            .fill(p.subtle_bg)
                            .border(1.0, p.card_border)
                            .center_y()
                            .child(
                                text_input(&s.cal_remaining_input, FONT_BODY)
                                    .key("rem-input")
                                    .label("剩余百分比")
                                    .color(p.text)
                                    .on_edit(|s: &mut UiState| &mut s.cal_remaining_input),
                            ),
                    ),
            )
            .child(
                col()
                    .gap(5.0)
                    .child(
                        text("距离下次重置（小时）")
                            .font(FONT_CAPTION)
                            .color(p.text_secondary),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(6.0)
                            .child(preset_hours_btn("1h", "1", p))
                            .child(preset_hours_btn("3h", "3", p))
                            .child(preset_hours_btn("5h", "5", p))
                            .child(preset_hours_btn("24h", "24", p))
                            .child(preset_hours_btn("7d", "168", p)),
                    )
                    .child(
                        el().key("hours-input-box")
                            .w_full()
                            .h(30.0)
                            .px(8.0)
                            .radius(radius::MD)
                            .fill(p.subtle_bg)
                            .border(1.0, p.card_border)
                            .center_y()
                            .child(
                                text_input(&s.cal_reset_hours_input, FONT_BODY)
                                    .key("hours-input")
                                    .label("距离重置小时数")
                                    .color(p.text)
                                    .on_edit(|s: &mut UiState| &mut s.cal_reset_hours_input),
                            ),
                    ),
            )
            .child(
                col()
                    .gap(5.0)
                    .child(
                        text("重置周期（到期自动滚转）")
                            .font(FONT_CAPTION)
                            .color(p.text_secondary),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(6.0)
                            .child(cycle_btn("5 小时", 300, s.cal_cycle_minutes, p))
                            .child(cycle_btn("24 小时", 1_440, s.cal_cycle_minutes, p))
                            .child(cycle_btn("7 天", 10_080, s.cal_cycle_minutes, p)),
                    ),
            )
            .child(
                row()
                    .key("btn-save-cal")
                    .role("button")
                    .w_full()
                    .h(32.0)
                    .center()
                    .radius(radius::MD)
                    .fill(p.accent_bg)
                    .hover(p.hover)
                    .on_press(|s: &mut UiState| match s.build_calibration_from_form() {
                        Ok(cal) => {
                            s.send(AppCommand::SaveAntigravityCalibration(cal));
                            s.feedback_banner = Some("已保存校准并刷新看板".to_string());
                            s.active_tab = ActiveTab::Overview;
                        }
                        Err(err) => {
                            s.feedback_banner = Some(err);
                        }
                    })
                    .child(
                        text("保存校准并立即生效")
                            .font(FONT_LABEL)
                            .color(p.accent),
                    ),
            ),
    );

    let avg_active = s.summary.aggregation_mode == AggregationMode::Average;
    stack = stack.child(
        col()
            .key("prefs-card")
            .w_full()
            .px(space::S3)
            .py(space::S3)
            .radius(radius::LG)
            .fill(p.card)
            .border(1.0, p.card_border)
            .gap(10.0)
            .child(text("看板与提醒设置").font(FONT_TITLE).color(p.text))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("菜单栏总量口径")
                            .grow(1.0)
                            .font(FONT_CAPTION)
                            .color(p.text_secondary),
                    )
                    .child(mode_choice_btn(
                        "平均剩余 %",
                        AggregationMode::Average,
                        avg_active,
                        p,
                    ))
                    .child(mode_choice_btn(
                        "最低剩余 %",
                        AggregationMode::Minimum,
                        !avg_active,
                        p,
                    )),
            )
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("低额度系统通知 (20% / 5%)")
                            .grow(1.0)
                            .font(FONT_CAPTION)
                            .color(p.text_secondary),
                    )
                    .child(
                        row()
                            .key("toggle-notify")
                            .role("button")
                            .h(24.0)
                            .px(10.0)
                            .center()
                            .radius(12.0)
                            .fill(if s.notifications_enabled {
                                p.badge_live_bg
                            } else {
                                p.subtle_bg
                            })
                            .hover(p.hover)
                            .on_press(|s: &mut UiState| {
                                s.notifications_enabled = !s.notifications_enabled;
                                s.send(AppCommand::ToggleNotifications);
                            })
                            .child(
                                text(if s.notifications_enabled {
                                    "已开启"
                                } else {
                                    "已关闭"
                                })
                                .font(FONT_BADGE)
                                .color(if s.notifications_enabled {
                                    p.green
                                } else {
                                    p.text_muted
                                }),
                            ),
                    ),
            ),
    );

    stack
}

fn footer_bar(s: &UiState, p: &Palette) -> El {
    let local_time = s.summary.refreshed_at.with_timezone(&Local);
    let refreshed_label = format!("更新于 {}", local_time.format("%H:%M:%S"));
    row()
        .key("footer")
        .w_full()
        .px(16.0)
        .py(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], p.card_border)
        .center_y()
        .gap(8.0)
        .child(
            text(refreshed_label)
                .grow(1.0)
                .font(FONT_BADGE)
                .color(p.text_muted),
        )
        .child(action_pill("btn-hide", "隐藏", p, |_, tx| {
            tx.close_window();
        }))
        .child(action_pill("btn-quit", "退出", p, |_, tx| {
            tx.quit();
        }))
}

fn action_pill(
    key: &'static str,
    label: &'static str,
    p: &Palette,
    on_press: impl Fn(&mut UiState, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(24.0)
        .px(10.0)
        .center()
        .radius(radius::MD)
        .fill(p.subtle_bg)
        .hover(p.hover)
        .on_press_tx(on_press)
        .child(text(label).font(FONT_BADGE).color(p.text_secondary))
}

fn preset_rem_btn(label: &'static str, value: &'static str, p: &Palette) -> El {
    row()
        .key(format!("preset-rem-{value}"))
        .role("button")
        .grow(1.0)
        .h(24.0)
        .center()
        .radius(radius::SM)
        .fill(p.subtle_bg)
        .hover(p.hover)
        .on_press(move |s: &mut UiState| {
            s.cal_remaining_input = TextEdit::new(value);
        })
        .child(text(label).font(FONT_BADGE).color(p.text_secondary))
}

fn preset_hours_btn(label: &'static str, value: &'static str, p: &Palette) -> El {
    row()
        .key(format!("preset-hr-{value}"))
        .role("button")
        .grow(1.0)
        .h(24.0)
        .center()
        .radius(radius::SM)
        .fill(p.subtle_bg)
        .hover(p.hover)
        .on_press(move |s: &mut UiState| {
            s.cal_reset_hours_input = TextEdit::new(value);
        })
        .child(text(label).font(FONT_BADGE).color(p.text_secondary))
}

fn cycle_btn(label: &'static str, mins: u32, current: u32, p: &Palette) -> El {
    let selected = mins == current;
    row()
        .key(format!("cycle-{mins}"))
        .role("button")
        .grow(1.0)
        .h(26.0)
        .center()
        .radius(radius::SM)
        .fill(if selected { p.accent_bg } else { p.subtle_bg })
        .hover(p.hover)
        .on_press(move |s: &mut UiState| {
            s.cal_cycle_minutes = mins;
        })
        .child(text(label).font(FONT_BADGE).color(if selected {
            p.accent
        } else {
            p.text_secondary
        }))
}

fn mode_choice_btn(
    label: &'static str,
    mode: AggregationMode,
    selected: bool,
    p: &Palette,
) -> El {
    row()
        .key(format!("mode-{mode:?}"))
        .role("button")
        .h(24.0)
        .px(8.0)
        .center()
        .radius(radius::SM)
        .fill(if selected { p.accent_bg } else { p.subtle_bg })
        .hover(p.hover)
        .on_press(move |s: &mut UiState| {
            s.summary.aggregation_mode = mode;
            s.send(AppCommand::SetAggregationMode(mode));
        })
        .child(text(label).font(FONT_BADGE).color(if selected {
            p.accent
        } else {
            p.text_secondary
        }))
}
