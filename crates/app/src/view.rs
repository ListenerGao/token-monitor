use chrono::Local;
use rune::tok::{TextStyle, motion, radius, space};
use rune::{
    Color, Cx, El, ScrollSpec, SystemMaterial, TextEdit, Tx, col, el, oklch, row, text, text_input,
};
use token_monitor_core::{
    DataSourceKind, ProviderQuota, QuotaSeverity, QuotaWindow, format_countdown, format_tokens,
};

use crate::state::{ActiveTab, AppCommand, UiState};

// Display & brand scale (above-the-fold architectural anchors).
const FONT_HERO: TextStyle = TextStyle::new(32.0, 700.0).features("'tnum' 1");
const FONT_BRAND: TextStyle = TextStyle::new(15.5, 700.0);

// Strict 3-step body scale differentiated by weight and color.
const FONT_SECTION: TextStyle = TextStyle::new(14.0, 650.0);
const FONT_BODY: TextStyle = TextStyle::new(12.5, 450.0);
const FONT_VALUE: TextStyle = TextStyle::new(12.5, 600.0).features("'tnum' 1");
const FONT_META: TextStyle = TextStyle::new(11.0, 450.0).features("'tnum' 1");
const FONT_META_STRONG: TextStyle = TextStyle::new(11.0, 600.0).features("'tnum' 1");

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
    amber_bg: Color,
    on_accent: Color,
    hover: Color,
    seg_trough: Color,
    seg_active: Color,
    switch_knob: Color,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            surface: oklch(0.185, 0.008, 252.0),
            card: oklch(0.232, 0.009, 252.0),
            card_border: oklch(0.312, 0.010, 250.0),
            subtle_bg: oklch(0.278, 0.010, 250.0),
            text: oklch(0.96, 0.004, 250.0),
            text_secondary: oklch(0.78, 0.009, 250.0),
            text_muted: oklch(0.64, 0.010, 248.0),
            bar_track: oklch(0.315, 0.010, 250.0),
            green: oklch(0.79, 0.13, 172.0),
            amber: oklch(0.80, 0.155, 76.0),
            red: oklch(0.68, 0.21, 24.0),
            accent: oklch(0.81, 0.115, 172.0),
            accent_bg: oklch(0.285, 0.042, 175.0),
            amber_bg: oklch(0.29, 0.055, 74.0),
            on_accent: oklch(0.17, 0.024, 180.0),
            hover: oklch(0.345, 0.012, 250.0),
            seg_trough: oklch(0.180, 0.008, 252.0),
            seg_active: oklch(0.315, 0.011, 250.0),
            switch_knob: oklch(0.98, 0.002, 250.0),
        }
    } else {
        Palette {
            surface: oklch(0.968, 0.004, 248.0),
            card: oklch(0.998, 0.001, 248.0),
            card_border: oklch(0.902, 0.006, 248.0),
            subtle_bg: oklch(0.935, 0.006, 248.0),
            text: oklch(0.165, 0.012, 255.0),
            text_secondary: oklch(0.39, 0.012, 252.0),
            text_muted: oklch(0.50, 0.012, 248.0),
            bar_track: oklch(0.916, 0.007, 248.0),
            green: oklch(0.49, 0.105, 175.0),
            amber: oklch(0.54, 0.14, 68.0),
            red: oklch(0.54, 0.21, 24.0),
            accent: oklch(0.44, 0.095, 178.0),
            accent_bg: oklch(0.935, 0.028, 176.0),
            amber_bg: oklch(0.94, 0.04, 72.0),
            on_accent: oklch(0.99, 0.002, 180.0),
            hover: oklch(0.892, 0.009, 248.0),
            seg_trough: oklch(0.932, 0.006, 248.0),
            seg_active: oklch(0.998, 0.001, 248.0),
            switch_knob: oklch(0.998, 0.001, 248.0),
        }
    }
}

fn color_for_percent(rem_pct: f64, p: &Palette) -> Color {
    if rem_pct <= 5.0 {
        p.red
    } else if rem_pct <= 20.0 {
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
                .fill(p.surface.alpha(0.92)),
        )
        .child(header_bar(s, &p))
        .child(
            col()
                .key("scroll-host")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .px(14.0)
                .py(11.0)
                .gap(10.0)
                .child(body),
        )
        .child(footer_bar(s, &p))
}

fn header_bar(s: &UiState, p: &Palette) -> El {
    let settings = s.active_tab == ActiveTab::Settings;
    let mut title_group = row()
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .child(text("Token Monitor").font(FONT_BRAND).color(p.text));
    if settings {
        title_group = title_group.child(text("设置").font(FONT_META).color(p.text_muted));
    }

    row()
        .key("header")
        .w_full()
        .px(14.0)
        .py(10.0)
        .center_y()
        .gap(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.card_border)
        .child(title_group)
        .child(toolbar_btn(
            "btn-refresh",
            if s.is_refreshing {
                "刷新中"
            } else {
                "刷新"
            },
            false,
            p,
            |s, _| {
                s.is_refreshing = true;
                s.send(AppCommand::RefreshNow);
            },
        ))
        .child(toolbar_btn(
            "btn-tab",
            if settings { "看板" } else { "设置" },
            settings,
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
    let white = oklch(0.985, 0.004, 240.0);
    let muted = oklch(0.76, 0.018, 225.0);
    let divider = oklch(0.38, 0.025, 228.0);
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

    let (status_dot, status_text, status_color, reset_accent) =
        match (summary.severity, summary.bottleneck()) {
            (QuotaSeverity::Critical, Some(bn)) => {
                let used = (100.0 - bn.remaining_percent.clamp(0.0, 100.0)).round();
                let color = oklch(0.84, 0.145, 24.0);
                (
                    color,
                    format!("{} 已用 {:.0}% · 额度告急", bn.subject_label(), used),
                    color,
                    color,
                )
            }
            (QuotaSeverity::Warning, Some(bn)) => {
                let used = (100.0 - bn.remaining_percent.clamp(0.0, 100.0)).round();
                let color = oklch(0.86, 0.135, 78.0);
                (
                    color,
                    format!(
                        "{} 已用 {:.0}% · 仅剩 {:.0}%",
                        bn.subject_label(),
                        used,
                        bn.remaining_percent.clamp(0.0, 100.0).round()
                    ),
                    color,
                    color,
                )
            }
            (QuotaSeverity::Normal, Some(bn)) => {
                let used = (100.0 - bn.remaining_percent.clamp(0.0, 100.0)).round();
                let dot = oklch(0.80, 0.135, 172.0);
                (
                    dot,
                    format!("状态充裕 · 最高已用 {} {:.0}%", bn.display_name, used),
                    oklch(0.88, 0.045, 185.0),
                    white,
                )
            }
            _ => (muted, "等待额度同步".to_string(), muted, white),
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
            .child(text(label).grow(1.0).font(FONT_META).color(muted))
            .child(text(value).font(FONT_VALUE).color(value_color))
    };

    let mut hero_line = row().center_y().gap(6.0).child(
        text(headline_tokens)
            .key("headline-tokens")
            .font(FONT_HERO)
            .color(white),
    );
    if !summary.providers.is_empty() {
        hero_line = hero_line.child(
            el().pt(10.0)
                .child(text("tokens").font(FONT_META).color(muted)),
        );
    }

    col()
        .key("summary-card")
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(9.0)
        .radius(radius::LG)
        .gradient(oklch(0.255, 0.036, 224.0), oklch(0.178, 0.026, 242.0))
        .border(1.0, oklch(0.34, 0.036, 224.0))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(kicker).font(FONT_META).color(muted))
                        .child(hero_line),
                )
                .child(
                    col()
                        .w(116.0)
                        .pl(12.0)
                        .gap(7.0)
                        .border_sides([0.0, 0.0, 0.0, 1.0], divider)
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
                ),
        )
        .child(
            row()
                .key("quota-health-line")
                .w_full()
                .pt(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], divider)
                .center_y()
                .gap(7.0)
                .child(el().w(6.0).h(6.0).radius(3.0).fill(status_dot))
                .child(
                    text(status_text)
                        .grow(1.0)
                        .truncate()
                        .font(FONT_META_STRONG)
                        .color(status_color),
                ),
        )
}

fn overview_body(s: &UiState, p: &Palette) -> El {
    let mut stack = col()
        .key("overview-list")
        .w_full()
        .gap(10.0)
        .child(summary_card(s));

    if s.summary.providers.is_empty() {
        stack = stack.child(
            col()
                .key("empty-state")
                .w_full()
                .px(14.0)
                .py(14.0)
                .radius(radius::LG)
                .fill(p.card)
                .border(1.0, p.card_border)
                .gap(5.0)
                .child(text("正在读取额度…").font(FONT_SECTION).color(p.text))
                .child(
                    text("首次同步后，这里会显示各平台的已用比例与重置倒计时。")
                        .font(FONT_BODY)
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
    let (plan_bg, plan_fg) = match provider.source_kind {
        DataSourceKind::LiveLocalLog | DataSourceKind::LiveCli | DataSourceKind::LiveApi => {
            (p.accent_bg, p.accent)
        }
        DataSourceKind::CalibratedTracked => (p.amber_bg, p.amber),
        DataSourceKind::Offline => (p.subtle_bg, p.text_muted),
    };

    let account_meta = provider
        .account_label
        .as_deref()
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| provider.source_kind.badge_label().to_string());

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
        .py(12.0)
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
                        .gap(7.0)
                        .child(
                            text(provider.display_name.clone())
                                .font(FONT_SECTION)
                                .color(p.text),
                        )
                        .child(
                            text(account_meta)
                                .min_w(0.0)
                                .truncate()
                                .font(FONT_META)
                                .color(p.text_muted),
                        ),
                )
                .child(
                    row()
                        .h(22.0)
                        .px(9.0)
                        .center()
                        .radius(11.0)
                        .fill(plan_bg)
                        .child(text(plan_text).font(FONT_META_STRONG).color(plan_fg)),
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
                        .font(FONT_BODY)
                        .color(p.text_secondary),
                )
                .child(if provider.provider_id == "antigravity" {
                    row()
                        .key("cta-calibrate-agy")
                        .role("button")
                        .h(30.0)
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
                                .font(FONT_VALUE)
                                .color(p.accent),
                        )
                } else {
                    el().h(0.0)
                }),
        );
    } else {
        let mut windows_col = col().w_full().gap(9.0);
        for win in &provider.windows {
            windows_col = windows_col.child(window_row(win, s, p));
        }
        card = card.child(windows_col);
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
            .pt(7.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], p.card_border)
            .center_y()
            .gap(8.0)
            .child(
                text(models_str)
                    .grow(1.0)
                    .truncate()
                    .font(FONT_META)
                    .color(p.text_muted),
            )
            .child(
                text(format!(
                    "{} 次 · {} tokens",
                    provider.today_requests,
                    format_tokens(provider.today_tokens)
                ))
                .font(FONT_META)
                .color(p.text_secondary),
            ),
    );

    card
}

fn window_used_percent(win: &QuotaWindow) -> f64 {
    if win.reset_elapsed {
        0.0
    } else {
        (100.0 - win.remaining_percent.clamp(0.0, 100.0)).clamp(0.0, 100.0)
    }
}

fn window_row(win: &QuotaWindow, s: &UiState, p: &Palette) -> El {
    let rem = if win.reset_elapsed {
        100.0
    } else {
        win.remaining_percent.clamp(0.0, 100.0)
    };
    let used = window_used_percent(win);
    let used_rounded = used.round();
    let bar_color = color_for_percent(rem, p);
    let pct_color = if used_rounded <= 0.0 {
        p.text_muted
    } else {
        bar_color
    };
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
                        .font(FONT_BODY)
                        .color(p.text),
                )
                .child(text(countdown).font(FONT_META).color(p.text_muted))
                .child(
                    row()
                        .w(60.0)
                        .center_y()
                        .justify_end()
                        .gap(3.0)
                        .child(text("已用").font(FONT_META).color(p.text_muted))
                        .child(
                            text(format!("{used_rounded:.0}%"))
                                .font(FONT_VALUE)
                                .color(pct_color),
                        ),
                ),
        )
        .child(
            row()
                .key(format!("track-{}", win.id))
                .w_full()
                .h(5.0)
                .radius(2.5)
                .fill(p.bar_track)
                .child(
                    el().key(format!("fill-{}", win.id))
                        .h_full()
                        .w_frac((used / 100.0) as f32)
                        .radius(2.5)
                        .fill(bar_color)
                        .motion(motion::SNAPPY),
                ),
        );

    if let Some(detail) = &win.detail {
        block = block.child(
            text(detail.clone())
                .w_full()
                .wrap()
                .font(FONT_META)
                .color(p.text_muted),
        );
    }

    block
}

fn settings_body(s: &UiState, p: &Palette) -> El {
    let mut stack = col().key("settings-body").w_full().gap(10.0);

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
                        .font(FONT_BODY)
                        .color(p.accent),
                ),
        );
    }

    let current_rem = s.cal_remaining_input.text.trim();
    let current_hours = s.cal_reset_hours_input.text.trim();

    stack = stack.child(
        col()
            .key("cal-card")
            .w_full()
            .px(14.0)
            .py(13.0)
            .radius(radius::LG)
            .fill(p.card)
            .border(1.0, p.card_border)
            .gap(11.0)
            .child(
                col()
                    .w_full()
                    .gap(3.0)
                    .child(text("Antigravity 手动校准").font(FONT_SECTION).color(p.text))
                    .child(
                        text("优先同步官方 CLI 额度；离线时使用下方校准基准。")
                            .w_full()
                            .wrap()
                            .font(FONT_META)
                            .color(p.text_muted),
                    ),
            )
            .child(
                col()
                    .gap(6.0)
                    .child(
                        text("当前剩余额度（%）")
                            .font(FONT_META_STRONG)
                            .color(p.text_secondary),
                    )
                    .child(
                        segmented_trough(p)
                            .child(preset_rem_seg("100%", "100", current_rem == "100", p))
                            .child(preset_rem_seg("80%", "80", current_rem == "80", p))
                            .child(preset_rem_seg("60%", "60", current_rem == "60", p))
                            .child(preset_rem_seg("40%", "40", current_rem == "40", p))
                            .child(preset_rem_seg("20%", "20", current_rem == "20", p)),
                    )
                    .child(
                        el().key("rem-input-box")
                            .w_full()
                            .h(32.0)
                            .px(10.0)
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
                    .gap(6.0)
                    .child(
                        text("距离下次重置（小时）")
                            .font(FONT_META_STRONG)
                            .color(p.text_secondary),
                    )
                    .child(
                        segmented_trough(p)
                            .child(preset_hours_seg("1h", "1", current_hours == "1", p))
                            .child(preset_hours_seg("3h", "3", current_hours == "3", p))
                            .child(preset_hours_seg("5h", "5", current_hours == "5", p))
                            .child(preset_hours_seg("24h", "24", current_hours == "24", p))
                            .child(preset_hours_seg("7d", "168", current_hours == "168", p)),
                    )
                    .child(
                        el().key("hours-input-box")
                            .w_full()
                            .h(32.0)
                            .px(10.0)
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
                    .gap(6.0)
                    .child(
                        text("重置周期")
                            .font(FONT_META_STRONG)
                            .color(p.text_secondary),
                    )
                    .child(
                        segmented_trough(p)
                            .child(cycle_seg("5 小时", 300, s.cal_cycle_minutes, p))
                            .child(cycle_seg("24 小时", 1_440, s.cal_cycle_minutes, p))
                            .child(cycle_seg("7 天", 10_080, s.cal_cycle_minutes, p)),
                    ),
            )
            .child(
                row()
                    .key("btn-save-cal")
                    .role("button")
                    .w_full()
                    .h(34.0)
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
                    .child(text("保存校准").font(FONT_VALUE).color(p.on_accent)),
            ),
    );

    stack = stack.child(
        col()
            .key("prefs-card")
            .w_full()
            .px(14.0)
            .py(12.0)
            .radius(radius::LG)
            .fill(p.card)
            .border(1.0, p.card_border)
            .gap(10.0)
            .child(text("提醒偏好").font(FONT_SECTION).color(p.text))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.0)
                    .child(
                        col()
                            .grow(1.0)
                            .gap(2.0)
                            .child(text("高负载预警通知").font(FONT_BODY).color(p.text))
                            .child(
                                text("已用达到 80% 与 95% 时发送系统提醒")
                                    .font(FONT_META)
                                    .color(p.text_muted),
                            ),
                    )
                    .child(toggle_switch(
                        "toggle-notify",
                        s.notifications_enabled,
                        p,
                        |s: &mut UiState| {
                            s.notifications_enabled = !s.notifications_enabled;
                            s.send(AppCommand::ToggleNotifications);
                        },
                    )),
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
        .px(14.0)
        .py(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], p.card_border)
        .center_y()
        .gap(4.0)
        .child(
            text(refreshed_label)
                .grow(1.0)
                .font(FONT_META)
                .color(p.text_muted),
        )
        .child(footer_btn("btn-hide", "隐藏", p, |_, tx| {
            tx.close_window();
        }))
        .child(footer_btn("btn-quit", "退出", p, |_, tx| {
            tx.quit();
        }))
}

fn toolbar_btn(
    key: &'static str,
    label: &'static str,
    active: bool,
    p: &Palette,
    on_press: impl Fn(&mut UiState, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(26.0)
        .px(10.0)
        .center()
        .radius(7.0)
        .fill(if active { p.accent_bg } else { p.subtle_bg })
        .hover(p.hover)
        .on_press_tx(on_press)
        .child(text(label).font(FONT_META_STRONG).color(if active {
            p.accent
        } else {
            p.text_secondary
        }))
}

fn footer_btn(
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
        .px(8.0)
        .center()
        .radius(6.0)
        .hover(p.subtle_bg)
        .on_press_tx(on_press)
        .child(text(label).font(FONT_META_STRONG).color(p.text_secondary))
}

fn segmented_trough(p: &Palette) -> El {
    row()
        .w_full()
        .px(2.0)
        .py(2.0)
        .gap(2.0)
        .radius(8.0)
        .fill(p.seg_trough)
}

fn segment_item(
    key: String,
    label: &'static str,
    selected: bool,
    p: &Palette,
    on_press: impl Fn(&mut UiState) + 'static,
) -> El {
    let base = row()
        .key(key)
        .role("button")
        .grow(1.0)
        .h(24.0)
        .center()
        .radius(6.0)
        .hover(if selected { p.seg_active } else { p.hover })
        .on_press(on_press)
        .child(text(label).font(FONT_META_STRONG).color(if selected {
            p.text
        } else {
            p.text_secondary
        }));

    if selected {
        base.fill(p.seg_active).border(1.0, p.card_border)
    } else {
        base
    }
}

fn preset_rem_seg(label: &'static str, value: &'static str, selected: bool, p: &Palette) -> El {
    segment_item(
        format!("preset-rem-{value}"),
        label,
        selected,
        p,
        move |s: &mut UiState| {
            s.cal_remaining_input = TextEdit::new(value);
        },
    )
}

fn preset_hours_seg(label: &'static str, value: &'static str, selected: bool, p: &Palette) -> El {
    segment_item(
        format!("preset-hr-{value}"),
        label,
        selected,
        p,
        move |s: &mut UiState| {
            s.cal_reset_hours_input = TextEdit::new(value);
        },
    )
}

fn cycle_seg(label: &'static str, mins: u32, current: u32, p: &Palette) -> El {
    segment_item(
        format!("cycle-{mins}"),
        label,
        mins == current,
        p,
        move |s: &mut UiState| {
            s.cal_cycle_minutes = mins;
        },
    )
}

fn toggle_switch(
    key: &'static str,
    on: bool,
    p: &Palette,
    on_press: impl Fn(&mut UiState) + 'static,
) -> El {
    let mut track = row()
        .key(key)
        .role("button")
        .label(if on { "关闭提醒" } else { "开启提醒" })
        .w(36.0)
        .h(20.0)
        .px(2.0)
        .center_y()
        .radius(10.0)
        .fill(if on { p.green } else { p.bar_track })
        .on_press(on_press);
    if on {
        track = track.justify_end();
    }
    track.child(
        el().w(16.0)
            .h(16.0)
            .radius(8.0)
            .fill(p.switch_knob)
            .motion(motion::SNAPPY),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_window(remaining_percent: f64, reset_elapsed: bool) -> QuotaWindow {
        QuotaWindow {
            id: "w".to_string(),
            label: "5 小时窗口".to_string(),
            window_minutes: Some(300),
            remaining_percent,
            used_percent: (100.0 - remaining_percent).clamp(0.0, 100.0),
            resets_at: None,
            reset_elapsed,
            detail: None,
        }
    }

    #[test]
    fn window_used_percent_inverts_remaining_and_clamps_boundaries() {
        assert!((window_used_percent(&sample_window(100.0, false)) - 0.0).abs() < 1e-6);
        assert!((window_used_percent(&sample_window(70.0, false)) - 30.0).abs() < 1e-6);
        assert!((window_used_percent(&sample_window(0.0, false)) - 100.0).abs() < 1e-6);
        assert!((window_used_percent(&sample_window(-10.0, false)) - 100.0).abs() < 1e-6);
        assert!((window_used_percent(&sample_window(120.0, false)) - 0.0).abs() < 1e-6);
        assert!((window_used_percent(&sample_window(15.0, true)) - 0.0).abs() < 1e-6);
    }
}
