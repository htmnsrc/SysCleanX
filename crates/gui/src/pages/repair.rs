use crate::icons::{self, Icon};
use crate::job::{take, Job};
use crate::shared::Shared;
use crate::theme::{self, card, figure, muted, pill, secondary, semibold, Kind};
use eframe::egui::{self, Id, RichText};
use std::collections::BTreeMap;
use syscleanx_core::broken::{self, Finding, Kind as FindingKind};
use syscleanx_core::guard::Guard;
use syscleanx_core::{format_bytes, settings, sys, uninstall};

pub struct Repair {
    findings: Option<Vec<Finding>>,
    scan_job: Option<Job<Vec<Finding>>>,
    fix_job: Option<Job<Vec<String>>>,
    hiber_job: Option<Job<Result<(), String>>>,
    /// Cached hiberfil.sys size (reading it every frame is wasteful).
    hiberfil: Option<Option<u64>>,
    /// Requested hibernation state while powercfg runs.
    hiber_pending: Option<bool>,
    confirm: bool,
}

impl Repair {
    pub fn new() -> Self {
        Repair { findings: None, scan_job: None, fix_job: None, hiber_job: None, hiberfil: None, hiber_pending: None, confirm: false }
    }

    /// Debug builds only: sample findings for UI screenshots.
    #[cfg(debug_assertions)]
    pub fn demo(&mut self) {
        let f = |kind, title: &str, detail: &str, checked| Finding::new(kind, title.into(), detail.into(), String::new(), checked);
        let mut appdata = f(FindingKind::AppData, "OldEditor", "No installed program matches this folder", false);
        appdata.size = 1_503_238_553;
        self.findings = Some(vec![
            f(FindingKind::Shortcut, "Photoshop CS6", "Points to missing C:\\Program Files\\Adobe\\Photoshop CS6\\Photoshop.exe", true),
            f(FindingKind::Shortcut, "Old Racing Game", "Points to missing D:\\Games\\OldRacing\\game.exe", true),
            f(FindingKind::StartupEntry, "OldUpdater", "\"C:\\Program Files\\Gone\\updater.exe\" --background", true),
            f(FindingKind::UninstallEntry, "Some Tool 1.2", "Uninstaller missing: C:\\Program Files\\SomeTool\\unins000.exe", true),
            f(FindingKind::Task, "LegacyAppUpdate", "\"C:\\Program Files (x86)\\Legacy\\update.exe\" /silent", true),
            appdata,
        ]);
        self.hiberfil = Some(Some(13_743_895_347));
    }

    fn busy(&self) -> bool {
        self.scan_job.is_some() || self.fix_job.is_some()
    }

    fn scan(&mut self, ctx: &egui::Context) {
        self.scan_job = Some(Job::spawn(ctx, |p| {
            p.set_label("Reading installed programs…");
            let apps = uninstall::list_apps();
            broken::scan(&apps, p)
        }));
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let ctx = ui.ctx().clone();
        let p = shared.pal;
        if let Some(r) = take(&mut self.scan_job) {
            match r {
                Ok(f) => self.findings = Some(f),
                Err(e) => shared.error(e),
            }
        }
        if let Some(r) = take(&mut self.fix_job) {
            match r {
                Ok(errors) if errors.is_empty() => shared.notify("Fixed. Backups are in the SysCleanX data folder."),
                Ok(errors) => shared.error(errors.join("\n")),
                Err(e) => shared.error(e),
            }
            self.scan(&ctx);
        }
        if let Some(r) = take(&mut self.hiber_job) {
            match r {
                Ok(Ok(())) => shared.notify("Hibernation setting changed."),
                Ok(Err(e)) | Err(e) => shared.error(e),
            }
            self.hiberfil = None;
            self.hiber_pending = None;
        }

        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            card(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Broken items & leftovers").font(semibold(15.0)));
                        ui.label(secondary(&p, "Registry entries are backed up before deletion; files go to the Recycle Bin").size(12.5));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let n = self.findings.as_ref().map(|f| f.iter().filter(|x| x.checked).count()).unwrap_or(0);
                        if self.findings.is_some() && pill(ui, &p, &format!("Fix ({n})"), Kind::Primary, n > 0 && !self.busy()).clicked() {
                            self.confirm = true;
                        }
                        let (label, kind) = if self.findings.is_some() { ("Scan again", Kind::Secondary) } else { ("Scan", Kind::Primary) };
                        if pill(ui, &p, label, kind, !self.busy()).clicked() {
                            self.scan(&ctx);
                        }
                    });
                });
                let progress = self.scan_job.as_ref().map(|j| j.progress.clone()).or_else(|| self.fix_job.as_ref().map(|j| j.progress.clone()));
                if let Some(pr) = progress {
                    ui.add_space(6.0);
                    theme::progress_row(ui, &p, &pr, false);
                }
                if let Some(findings) = &mut self.findings {
                    ui.add_space(6.0);
                    if findings.is_empty() {
                        ui.horizontal(|ui| {
                            icons::draw(ui, Icon::Check, 14.0, p.green);
                            ui.label(RichText::new("Nothing broken was found").color(p.green));
                        });
                    }
                    let mut by_kind: BTreeMap<FindingKind, Vec<&mut Finding>> = BTreeMap::new();
                    for f in findings.iter_mut() {
                        by_kind.entry(f.kind).or_default().push(f);
                    }
                    let mut first_kind = true;
                    for (kind, list) in by_kind {
                        if !first_kind {
                            ui.add_space(4.0);
                            theme::hairline(ui, &p);
                            ui.add_space(6.0);
                        } else {
                            ui.add_space(6.0);
                        }
                        first_kind = false;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(kind.label()).font(semibold(13.5)).color(p.text));
                            ui.label(figure(&p, format!("{} · {}", list.len(), kind.fix_label()), 11.5, false));
                        });
                        for f in list {
                            let mut toggle = false;
                            let resp = theme::hover_row(ui, &p, 34.0, |ui| {
                                toggle |= theme::check(ui, &p, f.checked, false, true).clicked();
                                ui.add_space(4.0);
                                let reserve = if f.size > 0 { 84.0 } else { 8.0 };
                                let left_w = (ui.available_width() - reserve).max(180.0);
                                ui.allocate_ui_with_layout(
                                    egui::Vec2::new(left_w, 24.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.label(RichText::new(&f.title).font(semibold(13.0)).color(p.text));
                                        ui.add(egui::Label::new(muted(&p, &f.detail).size(12.0)).truncate().selectable(false));
                                    },
                                );
                                if f.size > 0 {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(figure(&p, format_bytes(f.size), 12.0, false));
                                    });
                                }
                            });
                            if toggle || resp.on_hover_text(&f.target).clicked() {
                                f.checked = !f.checked;
                            }
                        }
                    }
                }
            });

            ui.add_space(12.0);
            let hiberfil = *self.hiberfil.get_or_insert_with(sys::hiberfil_size);
            card(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Hibernation file").font(semibold(15.0)));
                        let text = match hiberfil {
                            Some(size) => format!("hiberfil.sys uses {} — turning hibernation off frees it and disables Fast Startup", format_bytes(size)),
                            None => "Hibernation is off".to_string(),
                        };
                        ui.label(secondary(&p, text).size(12.5));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can = shared.admin && self.hiber_job.is_none() && cfg!(windows);
                        let mut on = self.hiber_pending.unwrap_or(hiberfil.is_some());
                        if theme::toggle(ui, &p, &mut on, can).changed() {
                            self.hiber_pending = Some(on);
                            self.hiber_job = Some(Job::spawn(&ctx, move |_| sys::set_hibernation(on)));
                        }
                    });
                });
                if !shared.admin {
                    ui.label(muted(&p, "Requires administrator.").size(12.0));
                }
            });
        });

        if self.confirm {
            let n = self.findings.as_ref().map(|f| f.iter().filter(|x| x.checked).count()).unwrap_or(0);
            let mut go = false;
            let mut cancel = false;
            let resp = egui::Modal::new(Id::unique("confirm-repair")).show(&ctx, |ui| {
                ui.set_width(400.0);
                theme::modal_title(ui, &format!("Fix {n} item(s)?"));
                ui.label(muted(&p, "Registry entries are exported to .reg backups first; files and folders go to the Recycle Bin."));
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    go = pill(ui, &p, "Fix", Kind::Primary, true).clicked();
                    cancel = pill(ui, &p, "Cancel", Kind::Secondary, true).clicked();
                });
            });
            if go {
                self.confirm = false;
                let chosen: Vec<Finding> = self.findings.as_ref().map(|f| f.iter().filter(|x| x.checked).cloned().collect()).unwrap_or_default();
                self.fix_job = Some(Job::spawn(&ctx, move |pr| {
                    pr.set_label("Fixing…");
                    broken::fix(&chosen, &Guard::system(), &settings::backups_dir())
                }));
            } else if cancel || resp.should_close() {
                self.confirm = false;
            }
        }
    }
}
