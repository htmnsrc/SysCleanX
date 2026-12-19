//! Crisp 1.5px-stroke vector line icons drawn directly via egui's Painter.
//!
//! Replaces all emoji glyphs across the UI so every icon shares one visual weight,
//! aligns inside a fixed square box, and renders identically on Windows and macOS.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Clean,
    Apps,
    Startup,
    Services,
    Debloat,
    Tools,
    Settings,
    Search,
    Refresh,
    Folder,
    Key,
    Lock,
    Check,
    Warning,
    Close,
    Shield,
}

/// Allocate a fixed square icon box and paint `icon` centered inside it.
pub fn draw(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), rect, icon, color);
    }
    resp
}

/// Paint `icon` centered inside `rect` with a consistent 1.5px stroke.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let sw = (s * 0.095).clamp(1.3, 1.75);
    let st = Stroke::new(sw, color);
    let p = |nx: f32, ny: f32| Pos2::new(c.x + nx * s * 0.5, c.y + ny * s * 0.5);

    match icon {
        Icon::Clean => {
            // Minimal layered sweep / disk clean mark (three calibrated horizontal tiers).
            painter.line_segment([p(-0.68, -0.48), p(0.68, -0.48)], st);
            painter.line_segment([p(-0.48, 0.0), p(0.68, 0.0)], st);
            painter.line_segment([p(-0.22, 0.48), p(0.68, 0.48)], st);
            painter.circle_filled(p(-0.66, 0.0), sw * 0.72, color);
            painter.circle_filled(p(-0.56, 0.48), sw * 0.72, color);
        }
        Icon::Apps => {
            // 2x2 uniform rounded grid.
            let cell = s * 0.31;
            let off = s * 0.21;
            let r = CornerRadius::same(2);
            for (dx, dy) in [(-off, -off), (off, -off), (-off, off), (off, off)] {
                let box_r = Rect::from_center_size(c + Vec2::new(dx, dy), Vec2::splat(cell));
                painter.rect_stroke(box_r, r, st, StrokeKind::Inside);
            }
        }
        Icon::Startup => {
            // Precision power / boot symbol (open arc + vertical stem).
            let r = s * 0.36;
            let steps = 16;
            let start = -0.35 * std::f32::consts::PI; // ~ -63 deg (upper right)
            let end = 1.35 * std::f32::consts::PI;    // ~ +243 deg (upper left)
            let mut prev = None;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let a = start + (end - start) * t;
                let pt = Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r);
                if let Some(p0) = prev {
                    painter.line_segment([p0, pt], st);
                }
                prev = Some(pt);
            }
            painter.line_segment([p(0.0, -0.78), p(0.0, -0.10)], st);
        }
        Icon::Services => {
            // Three horizontal control sliders (equalizer / service knobs).
            for (y, kx) in [(-0.48, -0.25), (0.0, 0.30), (0.48, -0.10)] {
                let r = s * 0.12;
                let lx = c.x - s * 0.38;
                let rx = c.x + s * 0.38;
                let cx = c.x + kx * s * 0.5;
                let cy = c.y + y * s * 0.5;
                if cx - r > lx {
                    painter.line_segment([Pos2::new(lx, cy), Pos2::new(cx - r, cy)], st);
                }
                if cx + r < rx {
                    painter.line_segment([Pos2::new(cx + r, cy), Pos2::new(rx, cy)], st);
                }
                painter.circle_stroke(Pos2::new(cx, cy), r, st);
            }
        }
        Icon::Debloat => {
            // Minimalist trim/declutter mark: clean rounded frame with crisp horizontal cut & corner lift.
            let body = Rect::from_min_max(p(-0.62, -0.58), p(0.62, 0.62));
            painter.rect_stroke(body, CornerRadius::same(3), st, StrokeKind::Inside);
            painter.line_segment([p(-0.28, 0.02), p(0.28, 0.02)], st);
        }
        Icon::Tools => {
            // Clean wrench / diagnostic caliper silhouette.
            painter.line_segment([p(-0.56, 0.56), p(0.18, -0.18)], st);
            // Open jaw circle at top-right.
            let hc = p(0.34, -0.34);
            let r = s * 0.23;
            let steps = 12;
            let start = 0.18 * std::f32::consts::PI;
            let end = 1.62 * std::f32::consts::PI;
            let mut prev = None;
            for i in 0..=steps {
                let a = start + (end - start) * (i as f32 / steps as f32);
                let pt = Pos2::new(hc.x + a.cos() * r, hc.y + a.sin() * r);
                if let Some(p0) = prev {
                    painter.line_segment([p0, pt], st);
                }
                prev = Some(pt);
            }
        }
        Icon::Settings => {
            // Minimal mechanical gear: outer ring, inner hub, 6 crisp radial ticks.
            let r_outer = s * 0.27;
            let r_tip = s * 0.42;
            painter.circle_stroke(c, r_outer, st);
            painter.circle_filled(c, s * 0.08, color);
            for i in 0..6 {
                let a = (i as f32 / 6.0) * TAU;
                let p0 = Pos2::new(c.x + a.cos() * r_outer, c.y + a.sin() * r_outer);
                let p1 = Pos2::new(c.x + a.cos() * r_tip, c.y + a.sin() * r_tip);
                painter.line_segment([p0, p1], st);
            }
        }
        Icon::Search => {
            let center = p(-0.14, -0.14);
            painter.circle_stroke(center, s * 0.29, st);
            painter.line_segment([p(0.28, 0.28), p(0.66, 0.66)], st);
        }
        Icon::Refresh => {
            let r = s * 0.34;
            let steps = 16;
            let start = -0.12 * std::f32::consts::PI;
            let end = 1.56 * std::f32::consts::PI;
            let mut prev = None;
            for i in 0..=steps {
                let a = start + (end - start) * (i as f32 / steps as f32);
                let pt = Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r);
                if let Some(p0) = prev {
                    painter.line_segment([p0, pt], st);
                }
                prev = Some(pt);
            }
            let tip = Pos2::new(c.x + end.cos() * r, c.y + end.sin() * r);
            painter.line_segment([tip, tip + Vec2::new(-s * 0.20, -s * 0.04)], st);
            painter.line_segment([tip, tip + Vec2::new(-s * 0.04, s * 0.20)], st);
        }
        Icon::Folder => {
            let pts = [
                p(-0.72, -0.46),
                p(-0.16, -0.46),
                p(0.02, -0.24),
                p(0.72, -0.24),
                p(0.72, 0.54),
                p(-0.72, 0.54),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([pts[5], pts[0]], st);
        }
        Icon::Key => {
            painter.circle_stroke(p(-0.34, 0.0), s * 0.21, st);
            painter.line_segment([p(0.08, 0.0), p(0.72, 0.0)], st);
            painter.line_segment([p(0.46, 0.0), p(0.46, 0.28)], st);
            painter.line_segment([p(0.68, 0.0), p(0.68, 0.24)], st);
        }
        Icon::Lock => {
            let body = Rect::from_min_max(p(-0.56, -0.04), p(0.56, 0.70));
            painter.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Inside);
            // Shackle arc.
            let sc = p(0.0, -0.10);
            let r = s * 0.22;
            let steps = 10;
            let mut prev = None;
            for i in 0..=steps {
                let a = std::f32::consts::PI + std::f32::consts::PI * (i as f32 / steps as f32);
                let pt = Pos2::new(sc.x + a.cos() * r, sc.y + a.sin() * r);
                if let Some(p0) = prev {
                    painter.line_segment([p0, pt], st);
                }
                prev = Some(pt);
            }
            painter.line_segment([Pos2::new(sc.x - r, sc.y), p(-0.44, -0.02)], st);
            painter.line_segment([Pos2::new(sc.x + r, sc.y), p(0.44, -0.02)], st);
        }
        Icon::Check => {
            painter.line_segment([p(-0.56, 0.04), p(-0.14, 0.46)], st);
            painter.line_segment([p(-0.14, 0.46), p(0.60, -0.44)], st);
        }
        Icon::Warning => {
            let top = p(0.0, -0.62);
            let bl = p(-0.68, 0.56);
            let br = p(0.68, 0.56);
            painter.line_segment([top, br], st);
            painter.line_segment([br, bl], st);
            painter.line_segment([bl, top], st);
            painter.line_segment([p(0.0, -0.18), p(0.0, 0.18)], st);
            painter.circle_filled(p(0.0, 0.38), sw * 0.65, color);
        }
        Icon::Close => {
            painter.line_segment([p(-0.46, -0.46), p(0.46, 0.46)], st);
            painter.line_segment([p(0.46, -0.46), p(-0.46, 0.46)], st);
        }
        Icon::Shield => {
            let pts = [
                p(0.0, -0.70),
                p(0.58, -0.42),
                p(0.54, 0.14),
                p(0.0, 0.72),
                p(-0.54, 0.14),
                p(-0.58, -0.42),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([pts[5], pts[0]], st);
        }
    }
}
