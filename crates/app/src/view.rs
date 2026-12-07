use chrono::Local;
use token_monitor_core::{
    AggregationMode, DataSourceKind, ProviderQuota, QuotaSeverity, QuotaWindow, format_countdown,
    format_tokens,
};
use rune::tok::{TextStyle, motion, radius, space};
use rune::{
    Color, Cx, El, ScrollSpec, SystemMaterial, TextEdit, Tx, col, el, oklch, row, text, text_input,
};

use crate::state::{ActiveTab, AppCommand, UiState};

const FONT_HEADLINE: TextStyle = TextStyle::new(29.0, 650.0).features("'tnum' 1");
const FONT_TITLE: TextStyle = TextStyle::new(15.0, 650.0);
const FONT_LABEL: TextStyle = TextStyle::new(13.0, 500.0);
const FONT_BODY: TextStyle = TextStyle::new(12.5, 400.0);
const FONT_CAPTION: TextStyle = TextStyle::new(11.5, 400.0).features("'tnum' 1");
const FONT_PLAN: TextStyle = TextStyle::new(11.0, 600.0);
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
    on_accent: Color,
    hover: Color,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            surface: oklch(0.225, 0.010, 155.0),
            card: oklch(0.274, 0.010, 155.0),
            card_border: oklch(0.355, 0.012, 150.0),
            subtle_bg: oklch(0.335, 0.012, 150.0),
            text: oklch(0.95, 0.004, 260.0),
            text_secondary: oklch(0.75, 0.01, 260.0),
            text_muted: oklch(0.70, 0.014, 220.0),
            bar_track: oklch(0.34, 0.015, 220.0),
            green: oklch(0.80, 0.12, 177.0),
            amber: oklch(0.78, 0.16, 75.0),
            red: oklch(0.66, 0.21, 25.0),
            accent: oklch(0.83, 0.105, 177.0),
            accent_bg: oklch(0.32, 0.045, 177.0),
            badge_live_bg: oklch(0.30, 0.034, 177.0),
            badge_cal_bg: oklch(0.29, 0.06, 75.0),
            on_accent: oklch(0.22, 0.03, 177.0),
            hover: oklch(0.39, 0.014, 150.0),
        }
    } else {
        Palette {
            surface: oklch(0.962, 0.012, 95.0),
            card: oklch(0.995, 0.003, 95.0),
            card_border: oklch(0.885, 0.011, 105.0),
            subtle_bg: oklch(0.904, 0.014, 128.0),
            text: oklch(0.18, 0.01, 260.0),
            text_secondary: oklch(0.42, 0.012, 260.0),
            text_muted: oklch(0.48, 0.014, 220.0),
            bar_track: oklch(0.908, 0.010, 128.0),
            green: oklch(0.48, 0.09, 176.0),
            amber: oklch(0.51, 0.125, 65.0),
            red: oklch(0.56, 0.21, 25.0),
            accent: oklch(0.44, 0.08, 177.0),
            accent_bg: oklch(0.91, 0.045, 177.0),
            badge_live_bg: oklch(0.93, 0.032, 177.0),
            badge_cal_bg: oklch(0.93, 0.05, 75.0),
            on_accent: oklch(0.99, 0.002, 177.0),
            hover: oklch(0.86, 0.018, 128.0),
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
        // AppKit replaces a material node's own fill. Paint the tint above its native blur.
        .child(
            el().pin(Some(1.0), Some(1.0), Some(1.0), Some(1.0))
                .radius(13.0)
                .fill(p.surface.alpha(0.90)),
        )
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
    let settings = s.active_tab == ActiveTab::Settings;
    row()
        .key("header")
        .w_full()
        .px(16.0)
        .py(10.0)
        .center_y()
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.card_border)
        .child(text("Token Monitor").font(FONT_TITLE).color(p.text))
        .child(
            text(if settings { "设置" } else { "额度与用量" })
                .grow(1.0)
                .font(FONT_CAPTION)
                .color(p.text_muted),
        )
        .child(action_pill(
            "btn-refresh",
            if s.is_refreshing {
                "刷新中"
            } else {
                "刷新"
            },
            p,
            |s, _| {
                s.is_refreshing = true;
                s.send(AppCommand::RefreshNow);
            },
        ))
        .child(action_pill(
            "btn-tab",
            if settings { "返回看板" } else { "设置" },
            p,
            |s, _| {
                s.feedback_banner = None;
                s.active_tab = match s.active_tab {
                    ActiveTab::Overview => ActiveTab::Settings,
                    ActiveTab::Settings => ActiveTab::Overview,
                };
            },
        ))
}

fn summary_card(s: &UiState) -> El {
    let white = oklch(0.98, 0.009, 170.0);
    let muted = oklch(0.81, 0.029, 175.0);
    let summary = &s.summary;
    let requests = summary.total_today_requests();
    let tokens = summary.total_today_tokens();
    let soonest_reset = summary.soonest_reset_at(s.now);

    let kicker = if summary.providers.is_empty() {
        "今日总消耗".to_string()
    } else {
        format!("今日总消耗 · {} 个平台", summary.providers.len())
    };
    let headline_tokens = if summary.providers.is_empty() {
        "--".to_string()
    } else {
        format_tokens(tokens)
    };

    let (pill_text, pill_bg, pill_fg, reset_accent) = match (summary.severity, summary.bottleneck()) {
        (QuotaSeverity::Critical, Some(bn)) => (
            format!("▲ {} 仅剩 {:.0}%", bn.subject_label(), bn.remaining_percent.round()),
            oklch(0.36, 0.095, 25.0),
            oklch(0.87, 0.11, 24.0),
            oklch(0.87, 0.11, 24.0),
        ),
        (QuotaSeverity::Warning, Some(bn)) => (
            format!("▲ {} 仅剩 {:.0}%", bn.subject_label(), bn.remaining_percent.round()),
            oklch(0.37, 0.072, 75.0),
            oklch(0.88, 0.115, 80.0),
            oklch(0.88, 0.115, 80.0),
        ),
        (QuotaSeverity::Normal, Some(bn)) => (
            format!(
                "● 全部充裕 · 最低 {} {:.0}%",
                bn.display_name,
                bn.remaining_percent.round()
            ),
            oklch(0.36, 0.052, 181.0),
            oklch(0.88, 0.095, 173.0),
            white,
        ),
        _ => (
            "○ 等待额度同步".to_string(),
            oklch(0.35, 0.032, 185.0),
            muted,
            white,
        ),
    };

    let reset_value = match soonest_reset {
        Some(ts) => format_countdown(Some(ts), s.now),
        None => "--".to_string(),
    };
    let reset_color = if soonest_reset.is_some() {
        reset_accent
    } else {
        muted
    };

    let metric = |label: &'static str, value: String, value_color: Color| {
        row()
            .w_full()
            .center_y()
            .gap(6.0)
            .child(text(label).grow(1.0).font(FONT_BADGE).color(muted))
            .child(text(value).font(FONT_LABEL).color(value_color))
    };

    row()
        .key("summary-card")
        .w_full()
        .px(14.0)
        .py(11.0)
        .gap(10.0)
        .center_y()
        .radius(radius::LG)
        .gradient(oklch(0.34, 0.052, 186.0), oklch(0.255, 0.035, 202.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(kicker).font(FONT_BADGE).color(muted))
                .child(
                    text(headline_tokens)
                        .key("headline-tokens")
                        .font(FONT_HEADLINE)
                        .color(white),
                )
                .child(
                    row().w_full().child(
                        row()
                            .key("quota-health-pill")
                            .h(21.0)
                            .px(8.0)
                            .center_y()
                            .radius(10.5)
                            .fill(pill_bg)
                            .child(text(pill_text).font(FONT_BADGE).color(pill_fg)),
                    ),
                ),
        )
        .child(
            col()
                .w(116.0)
                .pl(10.0)
                .gap(8.0)
                .border_sides([0.0, 0.0, 0.0, 1.0], oklch(0.48, 0.031, 180.0))
                .child(metric(
                    "今日请求",
                    if summary.providers.is_empty() {
                        "--".into()
                    } else {
                        requests.to_string()
                    },
                    white,
                ))
                .child(metric("最近重置", reset_value, reset_color)),
        )
}

fn overview_body(s: &UiState, p: &Palette) -> El {
    let mut stack = col()
        .key("overview-list")
        .w_full()
        .gap(space::S3)
        .child(summary_card(s));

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
                .child(text("正在读取额度…").font(FONT_LABEL).color(p.text))
                .child(
                    text("首次同步后，这里会显示各模型的额度和重置时间。")
                        .font(FONT_CAPTION)
                        .color(p.text_secondary),
                ),
        );
        return stack;
    }

    for provider in &s.summary.providers {
        stack = stack.child(provider_card(provider, s, p));
    }

    stack
}

fn provider_card(provider: &ProviderQuota, s: &UiState, p: &Palette) -> El {
    let plan_bg = match provider.source_kind {
        DataSourceKind::LiveLocalLog | DataSourceKind::LiveCli | DataSourceKind::LiveApi => {
            p.badge_live_bg
        }
        DataSourceKind::CalibratedTracked => p.badge_cal_bg,
        DataSourceKind::Offline => p.subtle_bg,
    };
    let plan_fg = match provider.source_kind {
        DataSourceKind::LiveLocalLog | DataSourceKind::LiveCli | DataSourceKind::LiveApi => p.green,
        DataSourceKind::CalibratedTracked => p.amber,
        DataSourceKind::Offline => p.text_muted,
    };

    let (left_pill_text, left_pill_bg, left_pill_fg) =
        if let Some(account) = provider.account_label.as_deref().filter(|a| !a.is_empty()) {
            (account.to_string(), p.subtle_bg, p.text_secondary)
        } else {
            (
                provider.source_kind.badge_label().to_string(),
                p.subtle_bg,
                p.text_muted,
            )
        };

    let plan_text = provider
        .plan_label
        .as_deref()
        .filter(|label| !label.is_empty())
        .unwrap_or("订阅套餐")
        .to_string();

    let mut card = col()
        .key(format!("card-{}", provider.provider_id))
        .w_full()
        .px(14.0)
        .py(14.0)
        .radius(radius::LG)
        .fill(p.card)
        .border(1.0, p.card_border)
        .gap(12.0)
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
                                .min_w(0.0)
                                .h(19.0)
                                .px(7.0)
                                .center()
                                .radius(9.5)
                                .fill(left_pill_bg)
                                .child(
                                    text(left_pill_text)
                                        .min_w(0.0)
                                        .truncate()
                                        .font(FONT_BADGE)
                                        .color(left_pill_fg),
                                ),
                        ),
                )
                .child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .center()
                        .radius(11.0)
                        .fill(plan_bg)
                        .child(text(plan_text).font(FONT_PLAN).color(plan_fg)),
                ),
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
                            text("手动校准 Antigravity")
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
                    "{} 次 · {} tokens",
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
        if rem >= 100.0 {
            "满额未使用"
        } else {
            "重置时间未知"
        }
        .to_string()
    } else {
        format!("{} 后重置", format_countdown(win.resets_at, s.now))
    };

    let mut block = col()
        .key(format!("win-{}", win.id))
        .w_full()
        .gap(6.0)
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
                .child(text(countdown).font(FONT_CAPTION).color(p.text_muted))
                .child(
                    row().w(36.0).justify_end().child(
                        text(format!("{:.0}%", rem.round()))
                            .font(FONT_LABEL)
                            .color(bar_color),
                    ),
                ),
        )
        .child(
            row()
                .key(format!("track-{}", win.id))
                .w_full()
                .h(4.0)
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
        block = block.child(
            text(detail.clone())
                .w_full()
                .wrap()
                .font(FONT_BADGE)
                .color(p.text_muted),
        );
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
            .child(text("Antigravity 手动校准").font(FONT_TITLE).color(p.text))
            .child(
                text("优先使用官方 CLI 额度。离线时，看板会使用这里的校准值。")
                    .w_full()
                    .wrap()
                    .font(FONT_BADGE)
                    .color(p.text_muted),
            )
            .child(
                col()
                    .gap(5.0)
                    .child(
                        text("当前剩余额度（%）")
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
                    .child(text("重置周期").font(FONT_CAPTION).color(p.text_secondary))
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
                    .fill(p.accent)
                    .hover(p.green)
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
                    .child(text("保存校准").font(FONT_LABEL).color(p.on_accent)),
            ),
    );

    let tokens_active = s.summary.aggregation_mode == AggregationMode::TodayTokens;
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
            .child(text("菜单栏与通知").font(FONT_TITLE).color(p.text))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("菜单栏显示")
                            .grow(1.0)
                            .font(FONT_CAPTION)
                            .color(p.text_secondary),
                    )
                    .child(mode_choice_btn(
                        "今日 Token",
                        AggregationMode::TodayTokens,
                        tokens_active,
                        p,
                    ))
                    .child(mode_choice_btn(
                        "最紧迫剩余 %",
                        AggregationMode::Minimum,
                        !tokens_active,
                        p,
                    )),
            )
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("低额度通知（20% / 5%）")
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
                                .color(
                                    if s.notifications_enabled {
                                        p.green
                                    } else {
                                        p.text_muted
                                    },
                                ),
                            ),
                    ),
            ),
    );

    stack
}

fn footer_bar(s: &UiState, p: &Palette) -> El {
    let local_time = s.summary.refreshed_at.with_timezone(&Local);
    let refreshed_label = if s.summary.providers.is_empty() {
        "等待首次同步".to_string()
    } else {
        format!("上次更新 {}", local_time.format("%H:%M:%S"))
    };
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
    const HEIGHT: f32 = 24.0;
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(HEIGHT)
        .px(10.0)
        .center()
        .radius(HEIGHT / 2.0)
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

fn mode_choice_btn(label: &'static str, mode: AggregationMode, selected: bool, p: &Palette) -> El {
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
            s.set_aggregation_mode(mode);
        })
        .child(text(label).font(FONT_BADGE).color(if selected {
            p.accent
        } else {
            p.text_secondary
        }))
}
