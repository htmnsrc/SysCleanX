use crate::icons::{self, Icon};
use crate::pages::{
    cleaner::Cleaner, debloat::Debloat, disk::Disk, duplicates::Duplicates, repair::Repair, services::ServicesPage,
    settings::SettingsPage, startup::StartupPage, uninstaller::Uninstaller,
};
use crate::shared::Shared;
use crate::theme::{self, ease_out, figure, mono, muted, semibold};
use crate::updater::Updater;
use eframe::egui::{self, Align2, Color32, Id, Margin, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2};
use std::time::Duration;
use syscleanx_core::settings::Settings;
use syscleanx_core::{format_bytes, sys, Engine};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Clean,
    Apps,
    Startup,
    Services,
    Debloat,
    Tools,
    Settings,
}

const NAV: &[(Page, Icon, &str)] = &[
    (Page::Clean, Icon::Clean, "Clean"),
    (Page::Apps, Icon::Apps, "Apps"),
    (Page::Startup, Icon::Startup, "Startup"),
    (Page::Services, Icon::Services, "Services"),
    (Page::Debloat, Icon::Debloat, "Debloat"),
    (Page::Tools, Icon::Tools, "Tools"),
    (Page::Settings, Icon::Settings, "Settings"),
];

const SERVICES_TABS: &[&str] = &["Optimize", "All services"];
const DEBLOAT_TABS: &[&str] = &["All", "Tweaks", "Store apps"];
const TOOLS_TABS: &[&str] = &["Repair", "Disk usage", "Duplicates"];
const NAV_H: f32 = 34.0;

pub struct SysCleanXApp {
    shared: Shared,
    logo: Option<egui::TextureHandle>,
    page: Page,
    services_tab: usize,
    debloat_tab: usize,
    tools_tab: usize,
    page_changed_at: f64,
    cleaner: Cleaner,
    uninstaller: Uninstaller,
    startup: StartupPage,
    services: ServicesPage,
    debloat: Debloat,
    repair: Repair,
    disk: Disk,
    duplicates: Duplicates,
    settings: SettingsPage,
    updater: Updater,
}

impl SysCleanXApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load();
        let (engine, warnings) = Engine::load();
        let mut shared = Shared::new(engine, settings, warnings);
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, &shared.pal);
        shared.refresh_drive(true);
        if shared.admin {
            // Older builds could register a weekly task for the (now removed) CLI.
            std::thread::spawn(sys::remove_legacy_schedule);
        }
        let logo = load_logo(&cc.egui_ctx);
        let check_on_startup = shared.settings.check_updates_on_startup;
        let mut updater = Updater::new();
        if check_on_startup && std::env::var("SYSCLEANX_DEMO").is_err() {
            updater.start_check(&cc.egui_ctx, false);
        }
        #[allow(unused_mut)]
        let mut app = SysCleanXApp {
            cleaner: Cleaner::new(&shared),
            shared,
            logo,
            page: Page::Clean,
            services_tab: 0,
            debloat_tab: 0,
            tools_tab: 0,
            page_changed_at: -10.0,
            uninstaller: Uninstaller::new(),
            startup: StartupPage::new(),
            services: ServicesPage::new(),
            debloat: Debloat::new(),
            repair: Repair::new(),
            disk: Disk::new(),
            duplicates: Duplicates::new(),
            settings: SettingsPage::new(),
            updater,
        };
        #[cfg(debug_assertions)]
        app.dev_overrides(&cc.egui_ctx);
        app
    }

    /// Debug builds only: SYSCLEANX_DEMO=1 fills pages with sample data and
    /// SYSCLEANX_PAGE=<name> opens a page (used for UI screenshots on non-Windows).
    #[cfg(debug_assertions)]
    fn dev_overrides(&mut self, ctx: &egui::Context) {
        if std::env::var("SYSCLEANX_DEMO").is_ok() {
            self.shared.admin = true;
            self.shared.drive = Some(crate::shared::Drive { label: "C:".into(), free: 412 << 30, total: 953 << 30 });
            self.shared.settings.last_clean = Some(
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) - 3 * 86_400,
            );
            self.shared.settings.total_freed = 14_200 << 20;
            self.cleaner.demo(&self.shared, ctx);
            self.uninstaller.demo();
            self.startup.demo();
            self.services.demo();
            self.debloat.demo();
            self.disk.demo();
            self.repair.demo();
            self.duplicates.demo();
            self.updater.demo();
        }
        if let Ok(name) = std::env::var("SYSCLEANX_PAGE") {
            let (page, tab) = match name.to_lowercase().as_str() {
                "apps" | "programs" => (Page::Apps, 0),
                "store" | "debloat" => (Page::Debloat, 0),
                "debloat-tweaks" => (Page::Debloat, 1),
                "debloat-apps" => (Page::Debloat, 2),
                "startup" => (Page::Startup, 0),
                "services" => (Page::Services, 0),
                "services-all" => (Page::Services, 1),
                "tools" | "repair" => (Page::Tools, 0),
                "disk" => (Page::Tools, 1),
                "duplicates" => (Page::Tools, 2),
                "settings" => (Page::Settings, 0),
                _ => (Page::Clean, 0),
            };
            self.page = page;
            self.services_tab = if page == Page::Services { tab } else { 0 };
            self.debloat_tab = if page == Page::Debloat { tab } else { 0 };
            self.tools_tab = if page == Page::Tools { tab } else { 0 };
        }
    }

    fn go(&mut self, ctx: &egui::Context, page: Page) {
        if self.page != page {
            self.page = page;
            self.page_changed_at = ctx.input(|i| i.time);
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let p = self.shared.pal;
        let ctx = ui.ctx().clone();
        let short_ver = {
            let mut parts = env!("CARGO_PKG_VERSION").split('.');
            match (parts.next(), parts.next()) {
                (Some(maj), Some(min)) => format!("v{maj}.{min}"),
                _ => format!("v{}", env!("CARGO_PKG_VERSION")),
            }
        };
        let (brand_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
        if ui.is_rect_visible(brand_rect) {
            let mut x = brand_rect.left() + 10.0;
            let cy = brand_rect.center().y;
            if let Some(tex) = &self.logo {
                let img_r = Rect::from_min_size(Pos2::new(x, cy - 11.0), Vec2::splat(22.0));
                ui.put(img_r, egui::Image::new((tex.id(), Vec2::splat(22.0))).corner_radius(5));
                x += 22.0 + 9.0;
            }
            let name_g = ui.painter().layout_no_wrap("SysCleanX".to_owned(), semibold(16.0), p.text);
            let name_pos = Pos2::new(x, cy - name_g.size().y * 0.5);
            let name_w = name_g.size().x;
            let name_bottom = name_pos.y + name_g.size().y;
            ui.painter().galley(name_pos, name_g, p.text);

            let ver_g = ui.painter().layout_no_wrap(short_ver, mono(10.5), p.muted);
            let ver_pos = Pos2::new(x + name_w + 2.0, name_bottom - ver_g.size().y - 1.5);
            ui.painter().galley(ver_pos, ver_g, p.muted);
        }
        ui.add_space(20.0);

        // Quiet surface-step highlight slides cleanly behind the active navigation row.
        let highlight = ui.painter().add(Shape::Noop);
        let mut selected_rect = None;
        let mut clicked = None;
        for (page, icon, label) in NAV {
            let selected = self.page == *page;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), NAV_H), Sense::click());
            let hover = ctx.animate_bool_with_time(resp.id, resp.hovered() && !selected, 0.14);
            if hover > 0.0 {
                ui.painter().rect_filled(rect, 8, p.hover.gamma_multiply(hover * 0.65));
            }
            let t = ctx.animate_bool_with_time(resp.id.with("sel"), selected, 0.16);
            let color = p.secondary.lerp_to_gamma(p.text, t.max(hover));
            let icon_color = p.muted.lerp_to_gamma(p.text, t.max(hover * 0.8));
            let icon_rect = Rect::from_center_size(rect.left_center() + Vec2::new(20.0, 0.0), Vec2::splat(15.0));
            icons::paint(ui.painter(), icon_rect, *icon, icon_color);
            ui.painter().text(
                rect.left_center() + Vec2::new(38.0, 0.0),
                Align2::LEFT_CENTER,
                label,
                semibold(13.5),
                color,
            );
            if *page == Page::Settings && self.updater.has_update() {
                ui.painter().circle_filled(rect.right_center() - Vec2::new(14.0, 0.0), 3.5, p.accent);
            }
            if selected {
                selected_rect = Some(rect);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                clicked = Some(*page);
            }
            ui.add_space(2.0);
        }
        if let Some(page) = clicked {
            self.go(&ctx, page);
        }
        if let Some(r) = selected_rect {
            let y = ctx.animate_value_with_time(Id::unique("nav-highlight-y"), r.top(), 0.18);
            let rect = Rect::from_min_size(Pos2::new(r.left(), y), r.size());
            let fill = if p.light { p.elevated } else { p.hover };
            let mut shapes = vec![
                Shape::rect_filled(rect, 8, fill),
                Shape::rect_stroke(rect, 8, Stroke::new(1.0, p.border), StrokeKind::Inside),
            ];
            if !p.light {
                shapes.push(Shape::line_segment(
                    [Pos2::new(rect.left() + 8.0, rect.top() + 1.0), Pos2::new(rect.right() - 8.0, rect.top() + 1.0)],
                    Stroke::new(1.0, p.top_highlight),
                ));
            }
            ui.painter().set(highlight, Shape::Vec(shapes));
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            if self.shared.admin {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    icons::draw(ui, Icon::Shield, 13.0, p.green);
                    ui.label(muted(&p, "Administrator").size(12.0));
                });
            } else {
                if theme::pill_sized(ui, &p, "Restart as admin", theme::Kind::Secondary, true, 30.0, 12.5).clicked()
                    && sys::relaunch_elevated("--elevated")
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                ui.label(muted(&p, "Limited mode: admin rights needed").size(11.5));
            }
            if let Some(d) = self.shared.drive.clone() {
                ui.add_space(12.0);
                let used = d.total.saturating_sub(d.free) as f32 / d.total.max(1) as f32;
                let w = ui.available_width() - 20.0;
                egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 0, bottom: 0 }).show(ui, |ui| {
                    ui.allocate_ui_with_layout(Vec2::new(w, 46.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&d.label).font(mono(12.0)).color(p.text));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(figure(&p, format!("{} free", format_bytes(d.free)), 11.5, false));
                            });
                        });
                        let bar_col = if used > 0.9 { p.amber } else { p.secondary };
                        theme::mini_bar(ui, &p, used, bar_col, w);
                        ui.label(figure(&p, format!("of {} total", format_bytes(d.total)), 11.0, false));
                    });
                });
                ui.add_space(12.0);
                theme::hairline(ui, &p);
            }
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui, id: &str, tabs: &[&str], current: usize) -> usize {
        let p = self.shared.pal;
        match theme::segmented(ui, &p, id, tabs, Some(current)) {
            Some(i) if i != current => {
                self.page_changed_at = ui.ctx().input(|inp| inp.time);
                i
            }
            _ => current,
        }
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        let p = self.shared.pal;
        match self.page {
            Page::Clean => self.cleaner.ui(ui, &mut self.shared),
            Page::Apps => {
                theme::page_title(
                    ui,
                    &p,
                    "Apps",
                    "Uninstall programs together with leftover folders and registry keys",
                    |_| {},
                );
                self.uninstaller.ui(ui, &mut self.shared);
            }
            Page::Startup => {
                theme::page_title(ui, &p, "Startup", "Control what launches with Windows — every change is reversible", |_| {});
                self.startup.ui(ui, &mut self.shared);
            }
            Page::Services => {
                let sub = if self.services_tab == 0 {
                    "Pause unnecessary Windows background services — automatic backup before changes"
                } else {
                    "Inspect and configure every Windows service with live status and dependencies"
                };
                let mut tab = self.services_tab;
                theme::page_title(ui, &p, "Services", sub, |ui| tab = self.tabs(ui, "services-tabs", SERVICES_TABS, tab));
                self.services_tab = tab;
                self.services.ui(ui, &mut self.shared, &mut self.services_tab);
            }
            Page::Debloat => {
                let sub = match self.debloat_tab {
                    1 => "Toggle 30 reversible Windows AI, privacy, gaming, and Explorer settings",
                    2 => "Remove preinstalled Microsoft Store and built-in apps with safety locks",
                    _ => "Toggle reversible Windows settings and remove preinstalled Store apps",
                };
                let mut tab = self.debloat_tab;
                theme::page_title(ui, &p, "Debloat", sub, |ui| tab = self.tabs(ui, "debloat-tabs", DEBLOAT_TABS, tab));
                self.debloat_tab = tab;
                self.debloat.ui(ui, &mut self.shared, self.debloat_tab);
            }
            Page::Tools => {
                let sub = match self.tools_tab {
                    0 => "Fix broken shortcuts, dead startup entries and removed-program leftovers",
                    1 => "Inspect what fills your drives",
                    _ => "Find identical files by content and keep one copy",
                };
                let mut tab = self.tools_tab;
                theme::page_title(ui, &p, "Tools", sub, |ui| tab = self.tabs(ui, "tools-tabs", TOOLS_TABS, tab));
                self.tools_tab = tab;
                match self.tools_tab {
                    0 => self.repair.ui(ui, &mut self.shared),
                    1 => self.disk.ui(ui, &mut self.shared),
                    _ => self.duplicates.ui(ui, &mut self.shared),
                }
            }
            Page::Settings => {
                theme::page_title(ui, &p, "Settings", "Preferences save automatically", |_| {});
                self.settings.ui(ui, &mut self.shared, &mut self.updater);
            }
        }
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let p = self.shared.pal;
        let mut expired = false;
        if let Some(t) = &self.shared.toast {
            let ttl = if t.error { 9.0 } else { 4.5 };
            let age = t.at.elapsed().as_secs_f32();
            if age > ttl {
                expired = true;
            } else {
                let appear = ease_out(age / 0.25);
                let fade = ((ttl - age) / 0.3).clamp(0.0, 1.0);
                let offset = (1.0 - appear) * 24.0;
                egui::Area::new(Id::unique("toast"))
                    .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -22.0 + offset))
                    .interactable(false)
                    .show(ctx, |ui| {
                        ui.set_opacity(appear * fade);
                        let accent = if t.error { p.red } else { p.green };
                        egui::Frame::new()
                            .fill(p.card)
                            .stroke(Stroke::new(1.0, p.border_strong))
                            .corner_radius(10)
                            .inner_margin(Margin::symmetric(14, 10))
                            .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 20, spread: 0, color: Color32::from_black_alpha(if p.light { 18 } else { 90 }) })
                            .show(ui, |ui| {
                                ui.set_max_width(400.0);
                                ui.horizontal(|ui| {
                                    icons::draw(ui, if t.error { Icon::Warning } else { Icon::Check }, 15.0, accent);
                                    ui.add(egui::Label::new(&t.text).wrap());
                                });
                            });
                    });
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }
        if expired {
            self.shared.toast = None;
        }
    }
}

impl eframe::App for SysCleanXApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = self.shared.pal;
        self.cleaner.tick(&ctx, &mut self.shared);
        self.updater.tick(&ctx, &mut self.shared);
        self.shared.refresh_drive(false);

        let nav_resp = egui::Panel::left("nav")
            .resizable(false)
            .exact_size(224.0)
            .frame(egui::Frame::new().fill(p.sidebar).inner_margin(Margin { left: 12, right: 12, top: 20, bottom: 16 }))
            .show(ui, |ui| self.sidebar(ui));
        // Clean 1px right-edge hairline separating the sidebar from the canvas.
        let r = nav_resp.response.rect;
        ui.painter().line_segment(
            [Pos2::new(r.right(), r.top()), Pos2::new(r.right(), r.bottom())],
            Stroke::new(1.0, p.border),
        );

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin::symmetric(28, 24)))
            .show(ui, |ui| {
                // Short, crisp fade + 6px rise on page switch.
                let since = (ctx.input(|i| i.time) - self.page_changed_at) as f32;
                let t = ease_out(since / 0.18);
                if t < 1.0 {
                    ui.multiply_opacity(t);
                    ui.add_space((1.0 - t) * 6.0);
                    ctx.request_repaint();
                }
                self.page(ui);
            });

        self.toast(&ctx);
    }
}

/// Decode the embedded `assets/icon.png` and box-downsample to 64x64 so it renders
/// smoothly at small sidebar sizes on any GPU (including OpenGL 2.0 without mipmaps).
fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).ok()?;
    let (sw, sh) = (icon.width as usize, icon.height as usize);
    if sw == 0 || sh == 0 || icon.rgba.len() != sw * sh * 4 {
        return None;
    }
    let dst = 64usize;
    let rgba = if sw > dst && sh > dst {
        let mut out = vec![0u8; dst * dst * 4];
        for dy in 0..dst {
            let y0 = dy * sh / dst;
            let y1 = ((dy + 1) * sh / dst).max(y0 + 1).min(sh);
            for dx in 0..dst {
                let x0 = dx * sw / dst;
                let x1 = ((dx + 1) * sw / dst).max(x0 + 1).min(sw);
                let (mut r, mut g, mut b, mut a, mut count) = (0u64, 0u64, 0u64, 0u64, 0u64);
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let i = (sy * sw + sx) * 4;
                        let alpha = icon.rgba[i + 3] as u64;
                        r += icon.rgba[i] as u64 * alpha;
                        g += icon.rgba[i + 1] as u64 * alpha;
                        b += icon.rgba[i + 2] as u64 * alpha;
                        a += alpha;
                        count += 1;
                    }
                }
                let o = (dy * dst + dx) * 4;
                out[o] = r.checked_div(a).unwrap_or(0).min(255) as u8;
                out[o + 1] = g.checked_div(a).unwrap_or(0).min(255) as u8;
                out[o + 2] = b.checked_div(a).unwrap_or(0).min(255) as u8;
                out[o + 3] = (a / count.max(1)).min(255) as u8;
            }
        }
        out
    } else {
        icon.rgba
    };
    let (w, h) = if sw > dst && sh > dst { (dst, dst) } else { (sw, sh) };
    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    Some(ctx.load_texture("syscleanx-logo", img, egui::TextureOptions::LINEAR))
}
