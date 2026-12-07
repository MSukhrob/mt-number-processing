//! Small hand-drawn widgets and number formatting shared by all views.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::theme::*;

// ───────────── formatting ─────────────

/// 12345678 -> "12,345,678"
pub fn group(n: impl Into<i128>) -> String {
    let n: i128 = n.into();
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn group_usize(n: usize) -> String {
    group(n as i128)
}

/// Durations as people read them: "840 µs", "12.41 ms", "1.204 s".
pub fn time(d: Duration) -> String {
    let us = d.as_secs_f64() * 1e6;
    if us < 1000.0 {
        format!("{us:.0} µs")
    } else if us < 1e6 {
        format!("{:.2} ms", us / 1000.0)
    } else {
        format!("{:.3} s", us / 1e6)
    }
}

pub fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// "[0, 2,500,000)"
/// Positions start..end shown the way people say it: "0 to 9" (end included).
pub fn range(start: usize, end: usize) -> String {
    if end <= start {
        return "none".into();
    }
    format!("{} to {}", group_usize(start), group_usize(end - 1))
}

/// The CPUs a thread ran on, short enough for a table cell: "5", "5 → 7", "5 → … → 2".
pub fn cpu_path(cpus: &[u32]) -> String {
    match cpus {
        [] => "n/a".into(),
        [one] => one.to_string(),
        [a, b] => format!("{a} → {b}"),
        [first, .., last] => format!("{first} → … → {last}"),
    }
}

/// Every CPU a thread ran on, for the log: "5 → 7 → 2" (long paths are cut).
pub fn cpu_path_full(cpus: &[u32]) -> String {
    if cpus.is_empty() {
        return "n/a".into();
    }
    let shown: Vec<String> = cpus.iter().take(12).map(u32::to_string).collect();
    let more = if cpus.len() > 12 { format!(" … ({} moves in total)", cpus.len() - 1) } else { String::new() };
    shown.join(" → ") + &more
}

/// 3.8 -> "3.80x", 0.98 -> "0.98x", 0.25 -> "4.0x slower".
pub fn speedup(s: f64) -> String {
    if s >= 0.95 { format!("{s:.2}x") } else { format!("{:.1}x slower", 1.0 / s) }
}

// ───────────── text ─────────────

/// Small spaced-out capitals used as section labels.
pub fn caps(ui: &mut Ui, text: &str) -> Response {
    ui.label(egui::RichText::new(text.to_uppercase()).font(mono(10.5)).color(INK_FAINT).extra_letter_spacing(1.2))
}

/// A section label followed by a thin rule.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    caps(ui, title);
    hrule(ui, RULE);
    ui.add_space(2.0);
}

pub fn hrule(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, color));
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(egui::RichText::new(text.into()).font(sans(12.5)).color(INK_SOFT))
}

// ───────────── controls ─────────────

/// A row of joined buttons where exactly one is selected. Returns true when changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let height = 28.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let cell_w = rect.width() / options.len() as f32;
    let mut changed = false;

    for (i, (option, label)) in options.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(rect.left() + i as f32 * cell_w, rect.top()), vec2(cell_w, height));
        let id = ui.id().with(("segmented", label));
        let response = ui.interact(cell, id, Sense::click());
        let selected = *value == *option;
        let (fill, text) = if selected {
            (INK, SHEET)
        } else if response.hovered() {
            (RULE_SOFT, INK)
        } else {
            (FIELD, INK_SOFT)
        };
        ui.painter().rect_filled(cell, CornerRadius::ZERO, fill);
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, *label, sans(13.0), text);
        if i > 0 {
            ui.painter().vline(cell.left(), cell.y_range(), Stroke::new(1.0, RULE));
        }
        if response.clicked() && !selected {
            *value = *option;
            changed = true;
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, RULE), StrokeKind::Inside);
    changed
}

/// The big black button.
pub fn primary_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    big_button(ui, label, enabled, true)
}

/// An outlined button with the same size as the primary one.
pub fn secondary_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    big_button(ui, label, enabled, false)
}

fn big_button(ui: &mut Ui, label: &str, enabled: bool, filled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), sense);
    let hovered = enabled && response.hovered();
    let (fill, stroke, text) = match (enabled, filled) {
        (false, _) => (RULE_SOFT, RULE, INK_FAINT),
        (true, true) => (if hovered { Color32::from_rgb(0x36, 0x34, 0x2F) } else { INK }, INK, SHEET),
        (true, false) => (if hovered { RULE_SOFT } else { Color32::TRANSPARENT }, INK, INK),
    };
    ui.painter().rect(rect, CornerRadius::same(2), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, sans_bold(14.0), text);
    if enabled { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

/// A small text button for presets ("10k", "1M", ...).
pub fn chip(ui: &mut Ui, label: &str, active: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), mono(11.5), INK);
    let size = galley.size() + vec2(14.0, 8.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (fill, stroke, text) = if active {
        (INK, INK, SHEET)
    } else if response.hovered() {
        (RULE_SOFT, INK_SOFT, INK)
    } else {
        (FIELD, RULE, INK_SOFT)
    };
    ui.painter().rect(rect, CornerRadius::same(2), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, mono(11.5), text);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A labelled number in the summary strip.
pub struct Stat {
    pub label: String,
    pub value: String,
    pub color: Color32,
    pub weight: f32,
}

impl Stat {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Stat { label: label.into(), value: value.into(), color: INK, weight: 1.0 }
    }
    pub fn color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }
}

/// A strip of stats separated by thin vertical rules; widths follow the weights.
pub fn stat_row(ui: &mut Ui, stats: &[Stat]) {
    let height = 58.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(2), SHEET, Stroke::new(1.0, RULE), StrokeKind::Inside);
    let total: f32 = stats.iter().map(|s| s.weight).sum();
    let mut x = rect.left();
    for (i, stat) in stats.iter().enumerate() {
        let w = rect.width() * stat.weight / total;
        if i > 0 {
            painter.vline(x, rect.y_range().shrink(10.0), Stroke::new(1.0, RULE_SOFT));
        }
        let left = x + 14.0;
        painter.text(pos2(left, rect.top() + 12.0), Align2::LEFT_TOP, stat.label.to_uppercase(), mono(10.0), INK_FAINT);
        let value_font = fit_font(ui, &stat.value, w - 24.0, 20.0);
        painter.text(pos2(left, rect.bottom() - 11.0), Align2::LEFT_BOTTOM, &stat.value, value_font, stat.color);
        x += w;
    }
}

/// Largest mono-bold size (down to 12) at which `text` fits in `width`.
fn fit_font(ui: &Ui, text: &str, width: f32, max: f32) -> FontId {
    let mut size = max;
    while size > 12.0 {
        let w = ui.painter().layout_no_wrap(text.to_owned(), mono_bold(size), INK).size().x;
        if w <= width {
            break;
        }
        size -= 1.0;
    }
    mono_bold(size)
}

/// A flat progress bar.
pub fn paint_bar(ui: &Ui, rect: Rect, fraction: f32, color: Color32) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(1), tint(color, 0.16));
    let mut done = rect;
    done.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    if done.width() > 0.5 {
        painter.rect_filled(done, CornerRadius::same(1), color);
    }
}
