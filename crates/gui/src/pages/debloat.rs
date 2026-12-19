use crate::icons::Icon;
use crate::job::{take, Job};
use crate::shared::Shared;
use crate::theme::{self, badge, card, dot, figure, lock_badge, muted, pill, pill_sized, semibold, Kind, Palette};
use eframe::egui::{self, collapsing_header::CollapsingState, Align, Color32, CursorIcon, Id, Layout, Margin, RichText, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use syscleanx_core::bloat::{self, AppxPackage, Category};
use syscleanx_core::sys::{self, Stopped};
use syscleanx_core::tweaks::{
    self, DebloatCatalog, DebloatPreset, RiskLevel, TweakEntry, TweakState,
};

struct LoadPayload {
    pkgs: Result<Vec<AppxPackage>, String>,
    states: HashMap<String, TweakState>,
}

struct RunResult {
    tweaks_ok: usize,
    apps_removed: usize,
    reverted: bool,
    errors: Vec<(String, String)>,
}

fn risk_color(p: &Palette, risk: RiskLevel) -> Color32 {
    match risk {
        RiskLevel::Safe => p.dot_safe,
        RiskLevel::Moderate => p.dot_mid,
        RiskLevel::Aggressive => p.dot_high,
        RiskLevel::Critical => p.red,
    }
}

pub struct Debloat {
    catalog: DebloatCatalog,
    pkgs: Vec<AppxPackage>,
    tweak_states: HashMap<String, TweakState>,
    selected_apps: HashSet<String>,
    selected_tweaks: HashSet<String>,
    active_preset: Option<DebloatPreset>,
    tweak_category: Option<String>,
    show_all_apps: bool,
    unlock_critical: bool,
    deprovision: bool,
    loaded: bool,
    load_job: Option<Job<LoadPayload>>,
    run_job: Option<Job<Result<RunResult, String>>>,
    confirm_mode: Option<ConfirmMode>,
    show_preview: bool,
    preview_revert_tab: bool,
    log_lines: Arc<Mutex<Vec<String>>>,
    log_open: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConfirmMode {
    Apply,
    Revert,
}

impl Debloat {
    pub fn new() -> Self {
        Debloat {
            catalog: DebloatCatalog::load(),
            pkgs: Vec::new(),
            tweak_states: HashMap::new(),
            selected_apps: HashSet::new(),
            selected_tweaks: HashSet::new(),
            active_preset: None,
            tweak_category: None,
            show_all_apps: false,
            unlock_critical: false,
            deprovision: true,
            loaded: false,
            load_job: None,
            run_job: None,
            confirm_mode: None,
            show_preview: false,
            preview_revert_tab: false,
            log_lines: Arc::new(Mutex::new(Vec::new())),
            log_open: false,
        }
    }

    #[cfg(debug_assertions)]
    pub fn demo(&mut self) {
        self.loaded = true;
        self.pkgs.clear();
        for n in [
            "Microsoft.BingWeather",
            "Clipchamp.Clipchamp",
            "king.com.CandyCrushSaga",
            "Microsoft.GetHelp",
            "Microsoft.Copilot",
            "MicrosoftWindows.Client.WebExperience",
            "Microsoft.GamingApp",
            "Microsoft.YourPhone",
            "Microsoft.WindowsStore",
            "Microsoft.Windows.Photos",
            "SpotifyAB.SpotifyMusic",
        ] {
            let c = bloat::classify_detailed(n, false);
            self.pkgs.push(AppxPackage {
                name: n.into(),
                full_name: format!("{n}_1.0_x64"),
                version: "1.0.0.0".into(),
                category: c.category,
                protected: c.protected,
                friendly: c.friendly,
                app_category: c.app_category,
                description: c.description,
                risk: c.risk,
                reinstallable: c.reinstallable,
                presets: c.presets,
                in_catalog: c.in_catalog,
            });
        }
        self.pkgs.sort_by(|a, b| a.category.cmp(&b.category).then(a.risk.cmp(&b.risk)));
        for t in &self.catalog.tweaks {
            let state = match t.id.as_str() {
                "show-file-extensions" | "advertising-id-off" => TweakState::Active,
                _ => TweakState::Inactive,
            };
            self.tweak_states.insert(t.id.clone(), state);
        }
        self.apply_preset(DebloatPreset::Recommended);
    }

    fn reload(&mut self, ctx: &egui::Context) {
        let cat = self.catalog.clone();
        self.load_job = Some(Job::spawn(ctx, move |pr| {
            pr.set_label("Reading installed Store apps and Windows settings…");
            let pkgs = bloat::list();
            let states = tweaks::probe_all(&cat);
            LoadPayload { pkgs, states }
        }));
    }

    fn busy(&self) -> bool {
        self.load_job.is_some() || self.run_job.is_some()
    }

    fn apply_preset(&mut self, preset: DebloatPreset) {
        self.active_preset = Some(preset);
        self.selected_apps = self
            .pkgs
            .iter()
            .filter(|p| p.removable(self.unlock_critical) && p.presets.includes(preset))
            .map(|p| p.full_name.clone())
            .collect();
        self.selected_tweaks = self
            .catalog
            .tweaks
            .iter()
            .filter(|t| {
                t.presets.includes(preset)
                    && self.tweak_states.get(&t.id).copied() != Some(TweakState::Unsupported)
            })
            .map(|t| t.id.clone())
            .collect();
    }

    fn selected_app_list(&self) -> Vec<AppxPackage> {
        self.pkgs
            .iter()
            .filter(|p| self.selected_apps.contains(&p.full_name) && p.removable(self.unlock_critical))
            .cloned()
            .collect()
    }

    fn selected_tweak_list(&self) -> Vec<TweakEntry> {
        self.catalog
            .tweaks
            .iter()
            .filter(|t| self.selected_tweaks.contains(&t.id))
            .cloned()
            .collect()
    }

    fn spawn_execution(&mut self, ctx: &egui::Context, shared: &Shared, revert: bool) {
        let tweaks = self.selected_tweak_list();
        let apps = if revert { Vec::new() } else { self.selected_app_list() };
        let deprovision = self.deprovision && shared.admin;
        let unlock_critical = self.unlock_critical;
        let restore = shared.settings.restore_point && shared.admin;
        let log_buf = self.log_lines.clone();
        if let Ok(mut guard) = log_buf.lock() {
            guard.clear();
        }
        self.log_open = true;

        self.run_job = Some(Job::spawn(ctx, move |pr| {
            let push_log = |line: String| {
                if let Ok(mut guard) = log_buf.lock() {
                    guard.push(line);
                }
            };

            if restore {
                let desc = if revert {
                    "SysCleanX revert tweaks"
                } else {
                    "SysCleanX debloat"
                };
                push_log(format!("Creating System Restore point ({desc})…"));
                let start = std::time::Instant::now();
                let result = sys::create_restore_point(desc, std::time::Duration::from_secs(300), || {
                    let s = start.elapsed().as_secs();
                    pr.set_label(format!(
                        "Creating a restore point… {}:{:02}  ·  Windows can take a few minutes",
                        s / 60,
                        s % 60
                    ));
                    !pr.is_cancelled()
                });
                match result {
                    Ok(()) => push_log("Restore point created.".into()),
                    Err(Stopped::Cancelled) => return Err("Cancelled. Nothing was changed.".into()),
                    Err(Stopped::TimedOut) => {
                        return Err("Windows didn't finish creating the restore point within 5 minutes, so nothing was changed. Turn off \"Restore point first\" to continue without one.".into());
                    }
                    Err(Stopped::Failed(e)) => {
                        return Err(format!(
                            "A restore point could not be created, so nothing was changed. Turn off \"Restore point first\" to continue.\n{e}"
                        ));
                    }
                }
            }

            let total = tweaks.len() + apps.len();
            pr.set_total(total);

            let mut errors = Vec::new();
            let mut tweaks_ok = 0usize;
            let mut apps_removed = 0usize;

            if !tweaks.is_empty() {
                let res = tweaks::execute_tweaks(&tweaks, revert, pr, &push_log);
                tweaks_ok = res.succeeded;
                errors.extend(res.errors);
            }

            if !revert && !apps.is_empty() {
                for (i, pkg) in apps.iter().enumerate() {
                    if pr.is_cancelled() {
                        let left = apps.len() - i;
                        push_log(format!("Stopped: {left} app(s) were not removed."));
                        errors.push(("Stopped".into(), format!("{left} app(s) were not removed")));
                        break;
                    }
                    pr.set_label(format!("Removing {}…", pkg.friendly));
                    push_log(format!("=== Removing app: {} ===", pkg.friendly));
                    let app_errs = bloat::remove_with_options(
                        std::slice::from_ref(pkg),
                        deprovision,
                        unlock_critical,
                        &push_log,
                    );
                    if app_errs.is_empty() {
                        apps_removed += 1;
                    }
                    errors.extend(app_errs);
                    pr.step();
                }
            }

            Ok(RunResult {
                tweaks_ok,
                apps_removed,
                reverted: revert,
                errors,
            })
        }));
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared, tab: usize) {
        let ctx = ui.ctx().clone();
        let p = shared.pal;

        if !self.loaded {
            self.loaded = true;
            self.reload(&ctx);
        }

        if let Some(res) = take(&mut self.load_job) {
            match res {
                Ok(payload) => {
                    self.tweak_states = payload.states;
                    match payload.pkgs {
                        Ok(pkgs) => {
                            self.pkgs = pkgs;
                            if self.active_preset.is_none() && self.selected_apps.is_empty() && self.selected_tweaks.is_empty() {
                                self.apply_preset(DebloatPreset::Recommended);
                            }
                        }
                        Err(e) => shared.error(e),
                    }
                }
                Err(e) => shared.error(e),
            }
        }

        if let Some(res) = take(&mut self.run_job) {
            match res {
                Ok(Ok(out)) => {
                    if out.errors.is_empty() {
                        if out.reverted {
                            shared.notify(format!("Reverted {} setting(s).", out.tweaks_ok));
                        } else {
                            shared.notify(format!(
                                "Applied {} setting(s) and removed {} app(s).",
                                out.tweaks_ok, out.apps_removed
                            ));
                        }
                    } else {
                        let detail = out
                            .errors
                            .iter()
                            .take(4)
                            .map(|(n, e)| format!("{n}: {e}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        shared.error(format!("Completed with {} error(s):\n{detail}", out.errors.len()));
                    }
                    self.reload(&ctx);
                }
                Ok(Err(e)) | Err(e) => shared.error(e),
            }
        }

        let busy = self.busy();
        let can_change = shared.admin && !busy;
        let sel_apps_n = self.selected_app_list().len();
        let sel_tweaks_n = self.selected_tweaks.len();
        let total_selected = sel_apps_n + sel_tweaks_n;

        // Top presets & actions bar (strict 32px height, consistent left->right hierarchy)
        theme::toolbar(ui, |ui| {
            let presets = [DebloatPreset::Recommended, DebloatPreset::Extreme, DebloatPreset::Barebones];
            let labels: Vec<&str> = presets.iter().map(|x| x.label()).collect();
            let sel = self.active_preset.and_then(|ap| presets.iter().position(|&x| x == ap));
            if let Some(i) = theme::segmented(ui, &p, "debloat-presets", &labels, sel) {
                if !busy {
                    self.apply_preset(presets[i]);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pill(ui, &p, &format!("Run ({total_selected})"), Kind::Primary, total_selected > 0 && !busy).clicked() {
                    self.confirm_mode = Some(ConfirmMode::Apply);
                }
                if pill(ui, &p, &format!("Revert ({sel_tweaks_n})"), Kind::Secondary, sel_tweaks_n > 0 && !busy)
                    .on_hover_text("Restore selected Windows settings tweaks from saved snapshots (or Windows defaults)")
                    .clicked()
                {
                    self.confirm_mode = Some(ConfirmMode::Revert);
                }
                if pill(ui, &p, "Preview", Kind::Secondary, total_selected > 0)
                    .on_hover_text("Preview every exact reg, schtasks, and PowerShell command before running")
                    .clicked()
                {
                    self.preview_revert_tab = false;
                    self.show_preview = true;
                }
                if theme::toolbar_icon(ui, &p, Icon::Refresh, !busy, "Refresh apps and tweak status").clicked() {
                    self.reload(&ctx);
                }
            });
        });

        ui.add_space(8.0);

        // Safety & view toggles strip (exact 28px aligned row, Clear anchored right)
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 28.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (_, deprov_lbl) = theme::toggle_row(ui, &p, &mut self.deprovision, "New users", can_change);
                deprov_lbl.on_hover_text("Also deprovision removed Store apps so they don't return for new user accounts.");

                let (changed, rp_lbl) = theme::toggle_row(ui, &p, &mut shared.settings.restore_point, "Restore point", can_change);
                rp_lbl.on_hover_text("Create a System Restore point before running changes.");
                if changed {
                    shared.save();
                }

                let (crit_changed, crit_lbl) = theme::toggle_row(ui, &p, &mut self.unlock_critical, "Unlock critical", !busy);
                crit_lbl.on_hover_text("Unlock Critical built-in apps: Microsoft Store, Photos, Notepad, Terminal, Paint, Snipping Tool, and Calculator.");
                if crit_changed && !self.unlock_critical {
                    let crit_keys: HashSet<String> = self
                        .pkgs
                        .iter()
                        .filter(|pkg| pkg.risk == RiskLevel::Critical)
                        .map(|pkg| pkg.full_name.clone())
                        .collect();
                    self.selected_apps.retain(|k| !crit_keys.contains(k));
                }

                let (_, all_lbl) = theme::toggle_row(ui, &p, &mut self.show_all_apps, "All apps (Expert)", !busy);
                all_lbl.on_hover_text("Show all unlisted installed AppX packages and protected system components.");

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if total_selected > 0
                        && pill_sized(ui, &p, "Clear", Kind::Ghost, !busy, 26.0, 12.0).clicked()
                    {
                        self.selected_apps.clear();
                        self.selected_tweaks.clear();
                        self.active_preset = None;
                    }
                });
            },
        );

        ui.add_space(4.0);
        let progress = self
            .load_job
            .as_ref()
            .map(|j| j.progress.clone())
            .or_else(|| self.run_job.as_ref().map(|j| j.progress.clone()));
        if let Some(pr) = progress {
            theme::progress_row(ui, &p, &pr, false);
        }

        let log_snapshot: Vec<String> = self.log_lines.lock().map(|g| g.clone()).unwrap_or_default();
        let has_log = !log_snapshot.is_empty();
        let log_drawer_h = if has_log {
            if self.log_open { 164.0 } else { 42.0 }
        } else {
            0.0
        };
        let scroll_h = (ui.available_height() - log_drawer_h - if has_log { 8.0 } else { 0.0 }).max(200.0);

        let show_tweaks = tab == 0 || tab == 1;
        let show_apps = tab == 0 || tab == 2;

        egui::ScrollArea::vertical()
            .id_salt("debloat-main-scroll")
            .auto_shrink([false; 2])
            .max_height(scroll_h)
            .show(ui, |ui| {
                // ================================================================
                // Section 1: Windows Settings Tweaks (30 reversible tweaks)
                // ================================================================
                if show_tweaks {
                card(&p).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut tw_state = CollapsingState::load_with_default_open(&ctx, Id::unique("debloat-tweaks-card"), true);
                    let openness = tw_state.openness(&ctx);
                    let header = theme::hover_row(ui, &p, 38.0, |ui| {
                        ui.label(RichText::new("Windows settings tweaks").font(semibold(14.5)));
                        ui.label(figure(&p, format!("{sel_tweaks_n}/{} selected · reversible", self.catalog.tweaks.len()), 12.0, false));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| theme::chevron(ui, p.muted, openness));
                    });
                    if header.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        tw_state.toggle(ui);
                    }

                    tw_state.show_body_unindented(ui, |ui| {
                        // Category filter chips aligned with header & checkboxes
                        let cats = ["AI", "Privacy", "Gaming", "Explorer & UI", "System", "OneDrive & Edge"];
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(12.0);
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            if theme::filter_chip(ui, &p, "All", self.tweak_category.is_none()).clicked() {
                                self.tweak_category = None;
                            }
                            for c in cats {
                                let on = self.tweak_category.as_deref() == Some(c);
                                if theme::filter_chip(ui, &p, c, on).clicked() {
                                    self.tweak_category = if on { None } else { Some(c.into()) };
                                }
                            }
                        });
                        ui.add_space(6.0);

                        for tweak in &self.catalog.tweaks {
                            if let Some(cat) = &self.tweak_category {
                                if tweak.category != *cat {
                                    continue;
                                }
                            }
                            let state = self.tweak_states.get(&tweak.id).copied().unwrap_or(TweakState::Unknown);
                            let unsupported = state == TweakState::Unsupported;
                            let enabled = !busy && !unsupported;
                            let on = self.selected_tweaks.contains(&tweak.id);
                            let mut toggled = false;

                            let resp = theme::hover_row(ui, &p, 46.0, |ui| {
                                ui.add_space(4.0);
                                toggled |= theme::check(ui, &p, on, false, enabled).clicked();
                                ui.add_space(4.0);
                                dot(ui, risk_color(&p, tweak.risk_level)).on_hover_text(tweak.risk_level.label());
                                let text_w = (ui.available_width() - 188.0).max(160.0);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(text_w, 38.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&tweak.name)
                                                        .font(semibold(13.5))
                                                        .color(if unsupported { p.muted } else { p.text }),
                                                )
                                                .truncate(),
                                            );
                                            if tweak.risk_level == RiskLevel::Aggressive {
                                                badge(ui, "Aggressive", p.amber);
                                            }
                                        });
                                        ui.add(
                                            egui::Label::new(muted(&p, &tweak.description).size(12.0))
                                                .truncate(),
                                        );
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(64.0, 22.0),
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            ui.set_min_width(64.0);
                                            match state {
                                                TweakState::Active => {
                                                    badge(ui, "Active", p.green);
                                                }
                                                TweakState::Unsupported => {
                                                    badge(ui, "Win 11", p.muted);
                                                }
                                                TweakState::Inactive | TweakState::Unknown => {
                                                    ui.label(muted(&p, state.label()).size(11.5));
                                                }
                                            }
                                        },
                                    );
                                    ui.add_space(4.0);
                                    ui.label(muted(&p, &tweak.category).size(11.5));
                                });
                            });
                            let tooltip = format!("{}\n\nImpact: {}", tweak.description, tweak.impact);
                            let resp = resp.on_hover_text(tooltip);
                            if enabled && (toggled || resp.clicked()) {
                                self.active_preset = None;
                                if on {
                                    self.selected_tweaks.remove(&tweak.id);
                                } else {
                                    self.selected_tweaks.insert(tweak.id.clone());
                                }
                            }
                        }
                        ui.add_space(4.0);
                    });
                });
                }

                if show_tweaks && show_apps {
                    ui.add_space(12.0);
                }

                // ================================================================
                // Section 2: Microsoft Store Apps
                // ================================================================
                if show_apps {
                card(&p).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let groups: &[Category] = if self.show_all_apps {
                        &[Category::Bloat, Category::Optional, Category::Other]
                    } else {
                        &[Category::Bloat, Category::Optional]
                    };

                    let mut first_cat = true;
                    for &cat in groups {
                        let list: Vec<usize> = (0..self.pkgs.len())
                            .filter(|&i| self.pkgs[i].category == cat)
                            .collect();
                        if list.is_empty() {
                            continue;
                        }
                        if !first_cat {
                            theme::hairline(ui, &p);
                        }
                        first_cat = false;
                        let mut state = CollapsingState::load_with_default_open(
                            &ctx,
                            Id::unique(("debloat-apps", cat.label())),
                            cat != Category::Other,
                        );
                        let openness = state.openness(&ctx);
                        let picked = list
                            .iter()
                            .filter(|i| self.selected_apps.contains(&self.pkgs[**i].full_name))
                            .count();
                        let header = theme::hover_row(ui, &p, 40.0, |ui| {
                            ui.label(RichText::new(cat.label()).font(semibold(14.5)));
                            ui.label(figure(&p, format!("{picked}/{} selected", list.len()), 12.0, false));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| theme::chevron(ui, p.muted, openness));
                        });
                        if header.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            state.toggle(ui);
                        }

                        state.show_body_unindented(ui, |ui| {
                            for i in list {
                                let pkg = &self.pkgs[i];
                                let on = self.selected_apps.contains(&pkg.full_name);
                                let enabled = !busy && pkg.removable(self.unlock_critical);
                                let mut toggle = false;
                                let resp = theme::hover_row(ui, &p, 38.0, |ui| {
                                    ui.add_space(4.0);
                                    toggle |= theme::check(ui, &p, on, false, enabled).clicked();
                                    ui.add_space(4.0);
                                    dot(ui, risk_color(&p, pkg.risk)).on_hover_text(pkg.risk.label());
                                    ui.label(RichText::new(&pkg.friendly).size(13.5));
                                    if pkg.protected {
                                        lock_badge(ui, "Windows component", p.muted);
                                    } else if pkg.risk == RiskLevel::Critical {
                                        if self.unlock_critical {
                                            badge(ui, "Critical (unlocked)", p.red);
                                        } else {
                                            lock_badge(ui, "Critical", p.red);
                                        }
                                    } else if pkg.risk == RiskLevel::Aggressive {
                                        badge(ui, "Aggressive", p.amber);
                                    }
                                    if !pkg.reinstallable {
                                        badge(ui, "Not on Store", p.muted);
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(76.0, 22.0),
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.set_min_width(76.0);
                                                ui.label(figure(&p, &pkg.version, 11.5, false));
                                            },
                                        );
                                        ui.add_space(4.0);
                                        ui.label(muted(&p, &pkg.app_category).size(11.5));
                                    });
                                });
                                let tip = format!("{}\nPackage: {}", pkg.description, pkg.name);
                                let resp = resp.on_hover_text(tip);
                                if enabled && (toggle || resp.clicked()) {
                                    self.active_preset = None;
                                    let key = pkg.full_name.clone();
                                    if on {
                                        self.selected_apps.remove(&key);
                                    } else {
                                        self.selected_apps.insert(key);
                                    }
                                }
                            }
                            ui.add_space(4.0);
                        });
                    }
                    if self.pkgs.is_empty() && !busy {
                        ui.label(muted(&p, "No removable Store apps were found on this platform."));
                    }
                });
                }
                ui.add_space(10.0);
            });

        // Collapsible live execution log drawer
        if has_log {
            ui.add_space(8.0);
            card(&p).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let header = theme::hover_row(ui, &p, 26.0, |ui| {
                    ui.label(RichText::new(format!("Execution log ({} lines)", log_snapshot.len())).font(semibold(13.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        theme::chevron(ui, p.muted, if self.log_open { 1.0 } else { 0.0 });
                    });
                });
                if header.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.log_open = !self.log_open;
                }
                if self.log_open {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("debloat-log-scroll")
                        .stick_to_bottom(true)
                        .max_height(112.0)
                        .show(ui, |ui| {
                            for line in &log_snapshot {
                                let col = if line.contains("[error]") {
                                    p.red
                                } else if line.contains("[ok]") {
                                    p.green
                                } else if line.contains("[warn]") || line.contains("[skipped]") {
                                    p.amber
                                } else {
                                    p.muted
                                };
                                ui.label(RichText::new(line).size(11.5).monospace().color(col));
                            }
                        });
                }
            });
        }

        // Dry-run Preview Commands modal
        if self.show_preview {
            let sel_tweaks = self.selected_tweak_list();
            let sel_apps = self.selected_app_list();
            let deprov = self.deprovision;
            let mut close = false;
            let resp = egui::Modal::new(Id::unique("debloat-preview-modal")).show(&ctx, |ui| {
                ui.set_width(640.0);
                theme::modal_title(ui, "Preview commands (dry run)");
                ui.horizontal(|ui| {
                    if let Some(i) = theme::segmented(
                        ui,
                        &p,
                        "preview-mode",
                        &["Apply commands", "Revert commands"],
                        Some(self.preview_revert_tab as usize),
                    ) {
                        self.preview_revert_tab = i == 1;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(muted(&p, "Exact commands executed when you click Run / Revert").size(12.0));
                    });
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    if !sel_tweaks.is_empty() {
                        ui.label(RichText::new(format!("Windows settings tweaks ({})", sel_tweaks.len())).font(semibold(13.0)));
                        for t in &sel_tweaks {
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("# {}", t.name)).size(12.5).color(p.accent));
                            for cmd in tweaks::preview_commands(t, self.preview_revert_tab) {
                                ui.add(
                                    egui::Label::new(RichText::new(cmd).size(11.5).monospace().color(p.muted)).wrap(),
                                );
                            }
                        }
                    }
                    if !self.preview_revert_tab && !sel_apps.is_empty() {
                        ui.add_space(10.0);
                        ui.label(RichText::new(format!("Microsoft Store apps ({})", sel_apps.len())).font(semibold(13.0)));
                        for cmd in bloat::preview_remove_commands(&sel_apps, deprov) {
                            ui.add(
                                egui::Label::new(RichText::new(cmd).size(11.5).monospace().color(p.muted)).wrap(),
                            );
                        }
                    }
                    if self.preview_revert_tab && sel_tweaks.is_empty() {
                        ui.label(muted(&p, "No Windows settings tweaks selected to revert.").size(12.5));
                    }
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = pill(ui, &p, "Close", Kind::Secondary, true).clicked();
                });
            });
            if close || resp.should_close() {
                self.show_preview = false;
            }
        }

        // Confirmation modal (Apply or Revert)
        if let Some(mode) = self.confirm_mode {
            let revert = mode == ConfirmMode::Revert;
            let sel_tweaks = self.selected_tweak_list();
            let sel_apps = if revert { Vec::new() } else { self.selected_app_list() };
            let mut go = false;
            let mut cancel = false;
            let title = if revert {
                format!("Revert {} Windows setting(s)?", sel_tweaks.len())
            } else {
                format!("Apply {} tweak(s) & remove {} app(s)?", sel_tweaks.len(), sel_apps.len())
            };
            let resp = egui::Modal::new(Id::unique("confirm-debloat-run")).show(&ctx, |ui| {
                ui.set_width(460.0);
                theme::modal_title(ui, &title);
                if revert {
                    ui.label(
                        muted(&p, "Saved pre-apply snapshots in %APPDATA%\\SysCleanX\\backups\\tweaks will be restored first, then Windows defaults.").size(12.5),
                    );
                } else {
                    ui.label(
                        muted(&p, "Current registry values for each tweak are backed up before changing.").size(12.5),
                    );
                }
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    if !sel_tweaks.is_empty() {
                        ui.label(RichText::new("Windows settings").font(semibold(13.0)));
                        for t in &sel_tweaks {
                            ui.label(format!("• {}", t.name));
                        }
                    }
                    if !sel_apps.is_empty() {
                        ui.add_space(6.0);
                        ui.label(RichText::new("Store apps").font(semibold(13.0)));
                        for a in &sel_apps {
                            ui.label(format!("• {}", a.friendly));
                        }
                    }
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let btn_label = if revert { "Revert" } else { "Run" };
                    let kind = if revert { Kind::Primary } else { Kind::Danger };
                    go = pill(ui, &p, btn_label, kind, true).clicked();
                    cancel = pill(ui, &p, "Cancel", Kind::Secondary, true).clicked();
                });
            });
            if go {
                self.confirm_mode = None;
                self.spawn_execution(&ctx, shared, revert);
            } else if cancel || resp.should_close() {
                self.confirm_mode = None;
            }
        }
    }
}
