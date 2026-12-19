//! Unslopped precision design system: graphite neutral ramp, 4px spacing grid,
//! nested radii, quiet hairlines, monospace figures, and restrained controls.
//! Inspired by Damir Sokolovsky's unslop (github.com/heydamir/unslop, CC BY 4.0).

use crate::icons::{self, Icon};
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Layout, Margin, Pos2, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, TextStyle, Ui, UiBuilder, Vec2,
};
use syscleanx_core::targets::Level;
use syscleanx_core::Progress;

#[derive(Clone, Copy)]
pub struct Palette {
    pub light: bool,
    /// Deepest surface (sidebar, recessed wells).
    pub sidebar: Color32,
    /// Main page canvas.
    pub bg: Color32,
    /// Primary card / surface container.
    pub card: Color32,
    /// Raised surface (inputs, secondary buttons, hover rows, active nav).
    pub hover: Color32,
    /// Active segment / elevated control surface.
    pub elevated: Color32,
    /// Quiet hairline border (text color at ~7-8% opacity).
    pub border: Color32,
    /// Stronger hairline for interactive inputs and hover borders.
    pub border_strong: Color32,
    /// Subtle 1px top inset highlight on dark raised controls (depth without glow).
    pub top_highlight: Color32,
    /// Primary text role.
    pub text: Color32,
    /// Secondary text role (body captions, labels, ghost buttons).
    pub secondary: Color32,
    /// Muted text & default icon role.
    pub muted: Color32,
    /// Subtle / disabled / tertiary text.
    pub faint: Color32,
    /// Primary CTA button fill (off-white on dark, charcoal on light).
    pub primary_bg: Color32,
    pub primary_bg_hover: Color32,
    pub primary_fg: Color32,
    /// Restrained single accent (reclaimable bar segment, active toggles, key indicators).
    pub accent: Color32,
    /// High-contrast text drawn on top of `accent`.
    pub on_accent: Color32,
    /// Toned semantic & indicator dot colors (no purple/blue-violet).
    pub green: Color32,
    pub amber: Color32,
    pub red: Color32,
    /// Tonal monochrome-to-warm indicator dot gradient (Safe -> Mid/Optional -> Expert/Caution).
    pub dot_safe: Color32,
    pub dot_mid: Color32,
    pub dot_high: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Curated restrained accent swatches: (name, dark-mode color, light-mode color).
/// Index 0 (Monochrome) is the default — crisp white on dark, obsidian on light.
pub const ACCENTS: &[(&str, Color32, Color32)] = &[
    ("Monochrome", rgb(0xed, 0xed, 0xed), rgb(0x18, 0x18, 0x1b)),
    ("Silver", rgb(0xa1, 0xa1, 0xaa), rgb(0x52, 0x52, 0x5b)),
    ("Teal", rgb(0x2f, 0xb7, 0xa3), rgb(0x0f, 0x8f, 0x7f)),
    ("Emerald", rgb(0x4c, 0xc3, 0x8a), rgb(0x16, 0xa3, 0x4a)),
    ("Amber", rgb(0xe5, 0xa9, 0x3c), rgb(0xb4, 0x53, 0x09)),
];

fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| (v as f32 / 255.0).powf(2.2);
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

pub fn palette(light: bool, accent: usize) -> Palette {
    let (_, dark_accent, light_accent) = ACCENTS[accent.min(ACCENTS.len() - 1)];
    let accent = if light { light_accent } else { dark_accent };
    let on_accent = if luminance(accent) > 0.36 { rgb(0x11, 0x11, 0x13) } else { Color32::WHITE };
    if light {
        Palette {
            light,
            sidebar: rgb(0xf3, 0xf3, 0xf5),
            bg: rgb(0xfa, 0xfa, 0xfa),
            card: rgb(0xff, 0xff, 0xff),
            hover: rgb(0xf1, 0xf1, 0xf3),
            elevated: rgb(0xff, 0xff, 0xff),
            border: rgb(0xe4, 0xe4, 0xe7),
            border_strong: rgb(0xd4, 0xd4, 0xd8),
            top_highlight: Color32::TRANSPARENT,
            text: rgb(0x17, 0x17, 0x17),
            secondary: rgb(0x52, 0x52, 0x52),
            muted: rgb(0x73, 0x73, 0x73),
            faint: rgb(0x9e, 0x9e, 0xa4),
            primary_bg: rgb(0x17, 0x17, 0x17),
            primary_bg_hover: rgb(0x2c, 0x2c, 0x30),
            primary_fg: Color32::WHITE,
            accent,
            on_accent,
            green: rgb(0x16, 0xa3, 0x4a),
            amber: rgb(0xd9, 0x6b, 0x16),
            red: rgb(0xdc, 0x26, 0x26),
            dot_safe: rgb(0x18, 0x18, 0x1b),
            dot_mid: rgb(0x16, 0xa3, 0x4a),
            dot_high: rgb(0xd9, 0x6b, 0x16),
        }
    } else {
        Palette {
            light,
            sidebar: rgb(0x0f, 0x0f, 0x10),
            bg: rgb(0x14, 0x14, 0x15),
            card: rgb(0x19, 0x19, 0x1b),
            hover: rgb(0x22, 0x22, 0x25),
            elevated: rgb(0x29, 0x29, 0x2d),
            border: rgb(0x26, 0x26, 0x2a),
            border_strong: rgb(0x36, 0x36, 0x3c),
            top_highlight: Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 20),
            text: rgb(0xed, 0xed, 0xed),
            secondary: rgb(0xa1, 0xa1, 0xa6),
            muted: rgb(0x7d, 0x7d, 0x84),
            faint: rgb(0x56, 0x56, 0x5e),
            primary_bg: rgb(0xed, 0xed, 0xed),
            primary_bg_hover: rgb(0xff, 0xff, 0xff),
            primary_fg: rgb(0x11, 0x11, 0x13),
            accent,
            on_accent,
            green: rgb(0x4c, 0xc3, 0x8a),
            amber: rgb(0xf0, 0x90, 0x35),
            red: rgb(0xe5, 0x48, 0x4d),
            dot_safe: rgb(0xed, 0xed, 0xed),
            dot_mid: rgb(0x4c, 0xc3, 0x8a),
            dot_high: rgb(0xf0, 0x90, 0x35),
        }
    }
}

/// Apply our graphite visuals. The theme is pinned so an OS light/dark switch while
/// the app is open cannot swap in egui's default chrome.
pub fn apply(ctx: &egui::Context, p: &Palette) {
    let theme = if p.light { egui::Theme::Light } else { egui::Theme::Dark };
    ctx.set_theme(if p.light { egui::ThemePreference::Light } else { egui::ThemePreference::Dark });
    let mut v = if p.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.border_strong);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = p.sidebar;
    v.faint_bg_color = p.hover;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.secondary;
    // Neutral table & text selection — never a purple wash.
    v.selection.bg_fill = p.hover;
    v.selection.stroke = Stroke::new(1.0, p.border_strong);
    v.warn_fg_color = p.amber;
    v.error_fg_color = p.red;
    if p.light {
        v.window_shadow = egui::epaint::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(16),
        };
    } else {
        v.window_shadow = egui::epaint::Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(120),
        };
    }

    let r = CornerRadius::same(8);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.weak_bg_fill = p.hover;
    v.widgets.inactive.bg_fill = p.hover;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.hovered.weak_bg_fill = p.elevated;
    v.widgets.hovered.bg_fill = p.elevated;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    v.widgets.active.bg_fill = p.elevated;
    v.widgets.active.weak_bg_fill = p.elevated;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.border_strong);
    ctx.set_visuals_of(theme, v);

    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.interaction.tooltip_delay = 0.3;
        s.interaction.selectable_labels = false;
        s.text_styles = [
            (TextStyle::Heading, FontId::new(22.0, FontFamily::Name("semibold".into()))),
            (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
        ]
        .into();
    });
}

/// Use native Segoe UI + Consolas on Windows (zero extra bundle weight), and clean
/// system fonts on macOS previews so typography has crisp medium/semibold weights.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let proportional = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.insert(FontFamily::Name("semibold".into()), proportional);

    let mut try_add = |key: &str, path: std::path::PathBuf, family: FontFamily, front: bool| -> bool {
        if let Ok(bytes) = std::fs::read(&path) {
            fonts.font_data.insert(key.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            let list = fonts.families.entry(family).or_default();
            if front {
                list.insert(0, key.into());
            } else {
                list.push(key.into());
            }
            return true;
        }
        false
    };

    if let Ok(root) = std::env::var("SystemRoot") {
        let dir = std::path::Path::new(&root).join("Fonts");
        try_add("segoe", dir.join("segoeui.ttf"), FontFamily::Proportional, true);
        try_add("segoe-sb", dir.join("seguisb.ttf"), FontFamily::Name("semibold".into()), true);
        try_add("segoe-sym", dir.join("seguisym.ttf"), FontFamily::Proportional, false);
        try_add("segoe-sym2", dir.join("seguisym.ttf"), FontFamily::Name("semibold".into()), false);
        try_add("consolas", dir.join("consola.ttf"), FontFamily::Monospace, true);
    } else if cfg!(target_os = "macos") {
        // Native macOS Inter / SF Pro / SF Mono if present for crisp dev previews.
        let sf_sans = std::path::PathBuf::from("/System/Library/Fonts/SFNS.ttf");
        let sf_mono = std::path::PathBuf::from("/System/Library/Fonts/SFNSMono.ttf");
        try_add("sf-sans", sf_sans.clone(), FontFamily::Proportional, true);
        try_add("sf-sans-sb", sf_sans, FontFamily::Name("semibold".into()), true);
        try_add("sf-mono", sf_mono, FontFamily::Monospace, true);
    }

    ctx.set_fonts(fonts);
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn secondary(p: &Palette, text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(p.secondary)
}

pub fn muted(p: &Palette, text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(p.muted)
}

/// Tabular monospace readout (sizes, RAM, counts, dates, versions).
pub fn figure(p: &Palette, text: impl Into<String>, size: f32, primary: bool) -> RichText {
    RichText::new(text.into())
        .font(mono(size))
        .color(if primary { p.text } else { p.muted })
}

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Precision hairline surface. Depth comes from surface step + 1px hairline on dark,
/// and a quiet 1px border + soft 2px shadow on light.
pub fn card(p: &Palette) -> egui::Frame {
    let mut f = egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(20, 16));
    if p.light {
        f = f.shadow(egui::epaint::Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: Color32::from_black_alpha(10),
        });
    }
    f
}

/// Exact 1px hairline horizontal divider.
pub fn hairline(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().line_segment(
            [Pos2::new(rect.left(), rect.center().y), Pos2::new(rect.right(), rect.center().y)],
            Stroke::new(1.0, p.border),
        );
    }
}

/// Exact 32px-tall vertically centered toolbar row so inputs, segmented controls,
/// toggles, icon buttons, and CTAs sit on one strict horizontal axis.
pub fn toolbar(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 32.0),
        Layout::left_to_right(Align::Center),
        add,
    );
}

/// Page title + concise subtitle (sentence case, no trailing period) with right controls.
pub fn page_title(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).font(semibold(24.0)).color(p.text));
            if !subtitle.is_empty() {
                ui.label(RichText::new(subtitle).size(13.0).color(p.secondary));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    ui.add_space(16.0);
}

/// Quiet exact-height micro-tag (20px tall, 4px radius, hairline stroke).
/// Drawn directly via painter so it never stretches to the parent row's height.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), semibold(11.0), color);
    let desired = Vec2::new(galley.size().x + 12.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 4, color.gamma_multiply(0.11));
        ui.painter().rect_stroke(rect, 4, Stroke::new(1.0, color.gamma_multiply(0.24)), StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    resp
}

/// Compact exact-height lock tag (20px tall) with crisp vector padlock icon.
pub fn lock_badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), semibold(11.0), color);
    let icon_w = 11.0;
    let gap = 4.0;
    let pad_x = 6.0;
    let desired = Vec2::new(pad_x * 2.0 + icon_w + gap + galley.size().x, 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 4, color.gamma_multiply(0.11));
        ui.painter().rect_stroke(rect, 4, Stroke::new(1.0, color.gamma_multiply(0.24)), StrokeKind::Inside);
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + pad_x + icon_w * 0.5, rect.center().y),
            Vec2::splat(icon_w),
        );
        icons::paint(ui.painter(), icon_rect, Icon::Lock, color);
        ui.painter().galley(
            Pos2::new(rect.left() + pad_x + icon_w + gap, rect.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
    }
    resp
}

pub fn level_color(p: &Palette, level: Level) -> Color32 {
    match level {
        Level::Safe => p.dot_safe,
        Level::Recommended => p.dot_mid,
        Level::Expert => p.dot_high,
    }
}

/// Small 6px semantic indicator dot.
pub fn dot(ui: &mut Ui, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.0, color);
    resp
}

/// "● Safe  ● Recommended  ● Expert" legend.
pub fn level_legend(ui: &mut Ui, p: &Palette) {
    for level in [Level::Expert, Level::Recommended, Level::Safe] {
        ui.label(RichText::new(level.label()).size(12.0).color(p.muted));
        dot(ui, level_color(p, level));
        ui.add_space(8.0);
    }
}

/// Thin calibrated bar (4px tall, 2px radius).
pub fn mini_bar(ui: &mut Ui, p: &Palette, fraction: f32, color: Color32, width: f32) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 4.0), Sense::hover());
    let f = ui.ctx().animate_value_with_time(resp.id, fraction.clamp(0.0, 1.0), 0.35);
    ui.painter().rect_filled(rect, 2, p.border_strong.gamma_multiply(0.65));
    if f > 0.0 {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new((rect.width() * f).max(3.0), rect.height())),
            2,
            color,
        );
    }
}

/// Stacked drive telemetry bar: used space (neutral), reclaimable junk (accent), free space (track).
pub fn drive_bar(ui: &mut Ui, p: &Palette, total: u64, free: u64, junk: u64) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
    let used = total.saturating_sub(free);
    let junk = junk.min(used);
    let frac = |v: u64| if total > 0 { v as f32 / total as f32 } else { 0.0 };
    let used_f = ui.ctx().animate_value_with_time(resp.id.with("used"), frac(used), 0.4);
    let junk_f = ui.ctx().animate_value_with_time(resp.id.with("junk"), frac(junk), 0.4);
    let painter = ui.painter();
    painter.rect_filled(rect, 3, p.hover);
    painter.rect_stroke(rect, 3, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let used_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width() * used_f, rect.height()));
    let used_fill = if p.light { rgb(0xb8, 0xb8, 0xc0) } else { rgb(0x46, 0x46, 0x4d) };
    painter.rect_filled(used_rect, 3, used_fill);
    if junk_f > 0.0 {
        let w = (rect.width() * junk_f).max(6.0).min(used_rect.width());
        let junk_rect = Rect::from_min_size(Pos2::new(used_rect.right() - w, rect.top()), Vec2::new(w, rect.height()));
        painter.rect_filled(junk_rect, 3, p.accent);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Danger,
    Secondary,
    Ghost,
}

/// Precision control button (radius 8, crisp 1px border & top highlight on dark).
pub fn pill_sized(ui: &mut Ui, p: &Palette, text: &str, kind: Kind, enabled: bool, height: f32, size: f32) -> Response {
    pill_impl(ui, p, text, kind, enabled, height, size, None)
}

/// Full-width precision control button matching a fixed column width.
pub fn pill_wide(ui: &mut Ui, p: &Palette, text: &str, kind: Kind, enabled: bool, width: f32) -> Response {
    pill_impl(ui, p, text, kind, enabled, 32.0, 13.0, Some(width))
}

#[allow(clippy::too_many_arguments)]
fn pill_impl(ui: &mut Ui, p: &Palette, text: &str, kind: Kind, enabled: bool, height: f32, size: f32, fixed_w: Option<f32>) -> Response {
    let (bg, bg_hover, fg, fg_hover, border) = match kind {
        Kind::Primary => (p.primary_bg, p.primary_bg_hover, p.primary_fg, p.primary_fg, Color32::TRANSPARENT),
        Kind::Danger => (p.red, p.red.lerp_to_gamma(Color32::WHITE, 0.12), Color32::WHITE, Color32::WHITE, Color32::TRANSPARENT),
        Kind::Secondary => (p.hover, p.elevated, p.text, p.text, p.border_strong),
        Kind::Ghost => (Color32::TRANSPARENT, p.hover, p.secondary, p.text, Color32::TRANSPARENT),
    };
    let galley_measure = ui.painter().layout_no_wrap(text.to_owned(), semibold(size), fg);
    let pad = if kind == Kind::Ghost { 10.0 } else { 14.0 };
    let w = fixed_w.unwrap_or(galley_measure.size().x + pad * 2.0);
    let desired = Vec2::new(w, height);
    let (rect, resp) = ui.allocate_exact_size(desired, if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let hover = ui.ctx().animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.14);
        let mut fill = bg.lerp_to_gamma(bg_hover, hover);
        let mut text_col = fg.lerp_to_gamma(fg_hover, hover);
        if !enabled {
            fill = fill.gamma_multiply(0.35);
            text_col = text_col.gamma_multiply(0.45);
        }
        let r = if enabled && resp.is_pointer_button_down_on() { rect.shrink(0.5) } else { rect };
        let radius = if height <= 26.0 { 6 } else { 8 };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(r, radius, fill);
        }
        if border != Color32::TRANSPARENT {
            let b = if enabled { border } else { border.gamma_multiply(0.4) };
            ui.painter().rect_stroke(r, radius, Stroke::new(1.0, b), StrokeKind::Inside);
        }
        // Subtle 1px top inset highlight on dark Secondary buttons for physical crispness.
        if !p.light && enabled && kind == Kind::Secondary {
            ui.painter().line_segment(
                [Pos2::new(r.left() + radius as f32, r.top() + 1.0), Pos2::new(r.right() - radius as f32, r.top() + 1.0)],
                Stroke::new(1.0, p.top_highlight),
            );
        }
        let galley = ui.painter().layout_no_wrap(text.to_owned(), semibold(size), text_col);
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, text_col);
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

pub fn pill(ui: &mut Ui, p: &Palette, text: &str, kind: Kind, enabled: bool) -> Response {
    pill_sized(ui, p, text, kind, enabled, 32.0, 13.0)
}

/// Square compact vector icon button (no emoji).
pub fn icon_button(ui: &mut Ui, p: &Palette, icon: Icon, enabled: bool, tooltip: &str) -> Response {
    icon_button_sized(ui, p, icon, enabled, tooltip, 28.0, false)
}

/// Toolbar-height (32x32) bordered icon button matching 32px toolbar controls.
pub fn toolbar_icon(ui: &mut Ui, p: &Palette, icon: Icon, enabled: bool, tooltip: &str) -> Response {
    icon_button_sized(ui, p, icon, enabled, tooltip, 32.0, true)
}

fn icon_button_sized(ui: &mut Ui, p: &Palette, icon: Icon, enabled: bool, tooltip: &str, size: f32, bordered: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let hover = ui.ctx().animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.14);
        let radius = if size >= 32.0 { 8 } else { 6 };
        if bordered {
            let fill = p.hover.lerp_to_gamma(p.elevated, hover);
            let fill = if enabled { fill } else { fill.gamma_multiply(0.4) };
            let b = if enabled { p.border_strong } else { p.border_strong.gamma_multiply(0.4) };
            ui.painter().rect_filled(rect, radius, fill);
            ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, b), StrokeKind::Inside);
            if !p.light && enabled {
                ui.painter().line_segment(
                    [Pos2::new(rect.left() + radius as f32, rect.top() + 1.0), Pos2::new(rect.right() - radius as f32, rect.top() + 1.0)],
                    Stroke::new(1.0, p.top_highlight),
                );
            }
        } else if hover > 0.0 {
            ui.painter().rect_filled(rect, radius, p.hover.gamma_multiply(hover));
        }
        let col = if enabled {
            p.secondary.lerp_to_gamma(p.text, hover)
        } else {
            p.faint.gamma_multiply(0.5)
        };
        icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(15.0)), icon, col);
    }
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    if tooltip.is_empty() { resp } else { resp.on_hover_text(tooltip) }
}

/// Exact 32px-tall single-line text input (with optional leading search icon).
pub fn search_input(ui: &mut Ui, p: &Palette, text: &mut String, hint: &str, width: f32) {
    text_input_32(ui, p, text, hint, width, true);
}

/// Exact 32px-tall path/text input matching toolbar segmented controls and buttons.
pub fn path_input(ui: &mut Ui, p: &Palette, text: &mut String, hint: &str, width: f32) {
    text_input_32(ui, p, text, hint, width, false);
}

fn text_input_32(ui: &mut Ui, p: &Palette, text: &mut String, hint: &str, width: f32, with_search: bool) {
    egui::Frame::new()
        .fill(p.sidebar)
        .stroke(Stroke::new(1.0, p.border_strong))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 0))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(60.0));
            ui.set_height(30.0); // + 2px stroke = exact 32px outer height
            ui.spacing_mut().interact_size.y = 18.0;
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if with_search {
                    icons::draw(ui, Icon::Search, 14.0, p.muted);
                }
                ui.add(
                    egui::TextEdit::singleline(text)
                        .frame(egui::Frame::NONE)
                        .desired_width(ui.available_width())
                        .margin(Margin::ZERO)
                        .hint_text(RichText::new(hint).size(13.0).color(p.muted)),
                );
            });
        });
}

/// Compact rectangular filter chip (6px radius, hairline border — never a bloated pill).
pub fn filter_chip(ui: &mut Ui, p: &Palette, text: &str, active: bool) -> Response {
    let fg = if active { p.primary_fg } else { p.secondary };
    let bg = if active { p.primary_bg } else { p.card };
    let border = if active { p.primary_bg } else { p.border };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), semibold(11.5), fg);
    let desired = Vec2::new(galley.size().x + 16.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if !active && resp.hovered() { p.hover } else { bg };
        let stroke = if !active && resp.hovered() { p.border_strong } else { border };
        ui.painter().rect_filled(rect, 6, fill);
        ui.painter().rect_stroke(rect, 6, Stroke::new(1.0, stroke), StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Calm monochrome checkbox (16x16, 4px radius) so long lists stay composed.
pub fn check(ui: &mut Ui, p: &Palette, on: bool, mixed: bool, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(resp.id, on || mixed, 0.14);
        let a = if enabled { 1.0 } else { 0.35 };
        let border = if enabled && resp.hovered() { p.secondary } else { p.border_strong };
        let painter = ui.painter();
        painter.rect_filled(rect, 4, p.primary_bg.gamma_multiply(t * a));
        painter.rect_stroke(
            rect,
            4,
            Stroke::new(1.25, border.lerp_to_gamma(p.primary_bg, t).gamma_multiply(a)),
            StrokeKind::Inside,
        );
        let stroke = Stroke::new(1.8, p.primary_fg.gamma_multiply(t * a));
        if mixed {
            painter.line_segment(
                [rect.left_center() + Vec2::new(4.0, 0.0), rect.right_center() - Vec2::new(4.0, 0.0)],
                stroke,
            );
        } else if t > 0.01 {
            let pt = |x: f32, y: f32| rect.min + Vec2::new(x * rect.width(), y * rect.height());
            painter.line_segment([pt(0.25, 0.52), pt(0.43, 0.70)], stroke);
            painter.line_segment([pt(0.43, 0.70), pt(0.77, 0.32)], stroke);
        }
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Precision on/off switch (32x18) using the single accent for ON state.
pub fn toggle(ui: &mut Ui, p: &Palette, on: &mut bool, enabled: bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(32.0, 18.0), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let t = ease_out(ui.ctx().animate_bool_with_time(resp.id, *on, 0.16));
        let a = if enabled { 1.0 } else { 0.4 };
        let off_track = if p.light { rgb(0xd4, 0xd4, 0xd8) } else { rgb(0x2f, 0x2f, 0x35) };
        let track = off_track.lerp_to_gamma(p.accent, t).gamma_multiply(a);
        ui.painter().rect_filled(rect, 9, track);
        let x = egui::lerp(rect.left() + 9.0..=rect.right() - 9.0, t);
        let knob = Color32::WHITE.lerp_to_gamma(p.on_accent, t);
        ui.painter().circle_filled(Pos2::new(x, rect.center().y), 6.5, knob.gamma_multiply(a));
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Switch with a clickable label. Allocates exact tight bounds (24px tall) and always
/// renders left-to-right (switch then label) centered on one horizontal axis.
pub fn toggle_row(ui: &mut Ui, p: &Palette, on: &mut bool, label: &str, enabled: bool) -> (bool, Response) {
    let color = if enabled { p.text } else { p.muted };
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(13.0), color)
        .size()
        .x;
    let size = Vec2::new(32.0 + 7.0 + text_w + 4.0, 24.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let mut changed = toggle(ui, p, on, enabled).changed();
        let l = ui.add(
            egui::Label::new(RichText::new(label).size(13.0).color(color))
                .sense(if enabled { Sense::click() } else { Sense::hover() }),
        );
        let l = if enabled { l.on_hover_cursor(CursorIcon::PointingHand) } else { l };
        if enabled && l.clicked() {
            *on = !*on;
            changed = true;
        }
        (changed, l)
    })
    .inner
}

/// Full-width row that steps cleanly to `p.hover` (radius 8, nested inside 12px cards).
pub fn hover_row(ui: &mut Ui, p: &Palette, height: f32, add: impl FnOnce(&mut Ui)) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.contains_pointer(), 0.12);
    if t > 0.0 && ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 8, p.hover.gamma_multiply(t));
    }
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(12.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    add(&mut child);
    resp
}

/// Crisp 1.5px vector chevron rotating from › (closed) to ⌄ (open).
pub fn chevron(ui: &mut Ui, color: Color32, openness: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    let c = rect.center();
    let rot = egui::emath::Rot2::from_angle(openness * std::f32::consts::FRAC_PI_2);
    let pts = [Vec2::new(-2.0, -4.5), Vec2::new(2.5, 0.0), Vec2::new(-2.0, 4.5)].map(|v| c + rot * v);
    let stroke = Stroke::new(1.5, color);
    ui.painter().line_segment([pts[0], pts[1]], stroke);
    ui.painter().line_segment([pts[1], pts[2]], stroke);
}

/// Precision segmented control with nested radius math (outer 8px, 2px inset, inner 6px).
pub fn segmented(ui: &mut Ui, p: &Palette, id: &str, options: &[&str], selected: Option<usize>) -> Option<usize> {
    let font = semibold(12.5);
    let max_w = options
        .iter()
        .map(|o| ui.painter().layout_no_wrap(o.to_string(), font.clone(), p.text).size().x)
        .fold(0.0, f32::max);
    let seg_w = (max_w + 22.0).max(60.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(seg_w * options.len() as f32 + 4.0, 32.0), Sense::hover());
    ui.painter().rect_filled(rect, 8, if p.light { p.hover } else { p.sidebar });
    ui.painter().rect_stroke(rect, 8, Stroke::new(1.0, p.border), StrokeKind::Inside);

    if let Some(sel) = selected {
        let target = rect.left() + 2.0 + seg_w * sel as f32;
        let x = ui.ctx().animate_value_with_time(Id::unique(("segmented", id)), target, 0.16);
        let knob = Rect::from_min_size(Pos2::new(x, rect.top() + 2.0), Vec2::new(seg_w, rect.height() - 4.0));
        ui.painter().rect_filled(knob, 6, p.elevated);
        ui.painter().rect_stroke(knob, 6, Stroke::new(1.0, p.border), StrokeKind::Inside);
        if !p.light {
            ui.painter().line_segment(
                [Pos2::new(knob.left() + 6.0, knob.top() + 1.0), Pos2::new(knob.right() - 6.0, knob.top() + 1.0)],
                Stroke::new(1.0, p.top_highlight),
            );
        }
    }
    let mut clicked = None;
    for (i, opt) in options.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(rect.left() + 2.0 + seg_w * i as f32, rect.top()), Vec2::new(seg_w, rect.height()));
        let resp = ui.interact(r, Id::unique(("segmented", id, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let color = if Some(i) == selected || resp.hovered() { p.text } else { p.muted };
        let g = ui.painter().layout_no_wrap(opt.to_string(), font.clone(), color);
        ui.painter().galley(r.center() - g.size() / 2.0, g, color);
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Thin progress bar: smooth fill, or calm sweep when total is unknown.
pub fn slim_progress(ui: &mut Ui, p: &Palette, fraction: Option<f32>) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2, p.hover);
    match fraction {
        Some(f) => {
            let f = ui.ctx().animate_value_with_time(resp.id, f.clamp(0.0, 1.0), 0.3);
            painter.rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width() * f, rect.height())), 2, p.accent);
        }
        None => {
            let w = rect.width() * 0.25;
            let x = ((ui.input(|i| i.time) as f32 * 0.7).fract() * (rect.width() + w)) - w;
            let seg = Rect::from_min_max(
                Pos2::new((rect.left() + x).max(rect.left()), rect.top()),
                Pos2::new((rect.left() + x + w).min(rect.right()), rect.bottom()),
            );
            painter.rect_filled(seg, 2, p.accent);
        }
    }
    ui.ctx().request_repaint();
}

/// Smoothly tweened byte readout.
pub fn animated_bytes(ui: &Ui, id: Id, bytes: u64) -> String {
    let target = (bytes as f64 / 1_048_576.0) as f32;
    let v = ui.ctx().animate_value_with_time(id, target, 0.5) as f64;
    syscleanx_core::format_bytes((v * 1_048_576.0).round().max(0.0) as u64)
}

/// Compact working indicator: spinner, label, cancel link and slim progress bar.
pub fn progress_row(ui: &mut Ui, p: &Palette, progress: &Progress, show_bytes: bool) -> bool {
    progress_row_ext(ui, p, progress, show_bytes, None).0
}

pub fn progress_row_ext(ui: &mut Ui, p: &Palette, progress: &Progress, show_bytes: bool, extra: Option<&str>) -> (bool, bool) {
    let mut cancel = false;
    let mut extra_clicked = false;
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(14.0).color(p.secondary));
        let mut label = progress.label();
        if show_bytes && progress.files() > 0 {
            label = format!(
                "{label}  ·  {} files, {}",
                syscleanx_core::format_count(progress.files()),
                syscleanx_core::format_bytes(progress.bytes())
            );
        }
        ui.add(egui::Label::new(RichText::new(label).color(p.secondary).size(12.5)).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if progress.is_cancelled() {
                ui.label(RichText::new("Stopping…").color(p.muted).size(12.5));
            } else {
                if pill_sized(ui, p, "Cancel", Kind::Ghost, true, 26.0, 12.5).clicked() {
                    progress.cancel();
                    cancel = true;
                }
                if let Some(label) = extra {
                    extra_clicked = pill_sized(ui, p, label, Kind::Ghost, true, 26.0, 12.5).clicked();
                }
            }
        });
    });
    slim_progress(ui, p, progress.fraction());
    ui.add_space(6.0);
    (cancel, extra_clicked)
}

pub fn modal_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semibold(17.0)));
    ui.add_space(4.0);
}

/// "3 days ago" style relative time for a unix timestamp.
pub fn ago(unix: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(unix);
    let s = now.saturating_sub(unix);
    match s {
        0..=89 => "just now".into(),
        90..=3_599 => format!("{} min ago", s / 60),
        3_600..=86_399 => format!("{} h ago", s / 3_600),
        86_400..=172_799 => "yesterday".into(),
        _ => format!("{} days ago", s / 86_400),
    }
}
