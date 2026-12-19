//! GUI state machine and Settings UI for the privacy-preserving in-app updater.

use crate::icons::{self, Icon};
use crate::job::{take, Job};
use crate::shared::Shared;
use crate::theme::{self, badge, card, figure, muted, pill, pill_sized, semibold, Kind};
use eframe::egui::{self, Align, Layout, RichText};
use std::path::PathBuf;
use syscleanx_core::format_bytes;
use syscleanx_core::updater::{self, ReleaseInfo, UpdateStatus, CURRENT_VERSION};

#[derive(Clone)]
pub enum UpdateUiState {
    Idle,
    Checking,
    UpToDate(String),
    Available(ReleaseInfo),
    Downloading(ReleaseInfo),
    Ready { info: ReleaseInfo, path: PathBuf },
    Error(String),
}

pub struct Updater {
    pub state: UpdateUiState,
    check_job: Option<Job<Result<UpdateStatus, String>>>,
    download_job: Option<Job<Result<PathBuf, String>>>,
    manual_check: bool,
}

impl Updater {
    pub fn new() -> Self {
        Updater {
            state: UpdateUiState::Idle,
            check_job: None,
            download_job: None,
            manual_check: false,
        }
    }

    #[cfg(debug_assertions)]
    pub fn demo(&mut self) {
        self.state = UpdateUiState::UpToDate(CURRENT_VERSION.to_string());
    }

    pub fn has_update(&self) -> bool {
        matches!(
            self.state,
            UpdateUiState::Available(_) | UpdateUiState::Downloading(_) | UpdateUiState::Ready { .. }
        )
    }

    pub fn busy(&self) -> bool {
        self.check_job.is_some() || self.download_job.is_some()
    }

    pub fn start_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.busy() {
            return;
        }
        self.manual_check = manual;
        self.state = UpdateUiState::Checking;
        self.check_job = Some(Job::spawn(ctx, |pr| {
            pr.set_label("Checking GitHub Releases…");
            updater::check_for_update()
        }));
    }

    fn start_download(&mut self, ctx: &egui::Context, info: ReleaseInfo) {
        if self.busy() {
            return;
        }
        self.state = UpdateUiState::Downloading(info.clone());
        self.download_job = Some(Job::spawn(ctx, move |pr| updater::download_installer(&info, pr)));
    }

    pub fn tick(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        if let Some(res) = take(&mut self.check_job) {
            match res {
                Ok(Ok(UpdateStatus::UpToDate { current })) => {
                    self.state = UpdateUiState::UpToDate(current.clone());
                    if self.manual_check {
                        shared.notify(format!("SysCleanX {current} is up to date."));
                    }
                }
                Ok(Ok(UpdateStatus::Available(info))) => {
                    let ver = info.version.clone();
                    self.state = UpdateUiState::Available(info);
                    if self.manual_check {
                        shared.notify(format!("SysCleanX {ver} is available."));
                    }
                }
                Ok(Err(e)) | Err(e) => {
                    if self.manual_check {
                        self.state = UpdateUiState::Error(e.clone());
                        shared.error(e);
                    } else {
                        // Silent on background startup checks when offline.
                        self.state = UpdateUiState::Idle;
                    }
                }
            }
        }

        if let Some(res) = take(&mut self.download_job) {
            let info = match &self.state {
                UpdateUiState::Downloading(info) => Some(info.clone()),
                _ => None,
            };
            match res {
                Ok(Ok(path)) => {
                    if let Some(info) = info {
                        self.state = UpdateUiState::Ready { info, path: path.clone() };
                    }
                    match updater::launch_installer(&path) {
                        Ok(()) => {
                            shared.notify("Installer launched. Closing SysCleanX so the upgrade can complete…");
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(e) => {
                            shared.notify(format!("Downloaded to {}. ({e})", path.display()));
                        }
                    }
                }
                Ok(Err(e)) | Err(e) => {
                    if let Some(info) = info {
                        self.state = UpdateUiState::Available(info);
                    } else {
                        self.state = UpdateUiState::Error(e.clone());
                    }
                    shared.error(e);
                }
            }
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let ctx = ui.ctx().clone();
        let p = shared.pal;

        card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::toolbar(ui, |ui| {
                ui.label(RichText::new("Updates").font(semibold(15.5)));
                badge(ui, &format!("v{CURRENT_VERSION}"), p.muted);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if pill(ui, &p, "Check for updates", Kind::Secondary, !self.busy()).clicked() {
                        self.start_check(&ctx, true);
                    }
                });
            });
            ui.label(
                muted(&p, "Offline by default — SysCleanX only connects to GitHub when you check")
                    .size(12.5),
            );
            ui.add_space(8.0);

            // Live status display
            let state_clone = self.state.clone();
            match state_clone {
                UpdateUiState::Idle => {}
                UpdateUiState::Checking => {
                    if let Some(job) = &self.check_job {
                        theme::progress_row(ui, &p, &job.progress, false);
                    }
                }
                UpdateUiState::UpToDate(v) => {
                    ui.horizontal(|ui| {
                        icons::draw(ui, Icon::Check, 13.0, p.green);
                        ui.label(figure(&p, format!("Up to date ({v})"), 12.5, false));
                    });
                    ui.add_space(4.0);
                }
                UpdateUiState::Available(info) => {
                    ui.horizontal(|ui| {
                        theme::dot(ui, p.accent);
                        ui.label(RichText::new(format!("SysCleanX {} is available", info.version)).font(semibold(13.5)));
                        if let Some(sz) = info.installer_size {
                            ui.label(muted(&p, format!("({})", format_bytes(sz))).size(12.0));
                        }
                    });
                    if !info.notes.trim().is_empty() {
                        ui.add_space(4.0);
                        let summary: String = info
                            .notes
                            .lines()
                            .filter(|l| !l.trim().is_empty())
                            .take(4)
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.add(egui::Label::new(muted(&p, summary).size(12.0)).wrap());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if info.installer_url.is_some()
                            && pill(ui, &p, "Update now", Kind::Primary, !self.busy()).clicked()
                        {
                            self.start_download(&ctx, info.clone());
                        }
                        if !info.html_url.is_empty() {
                            ui.hyperlink_to("View release on GitHub", &info.html_url);
                        }
                    });
                    ui.add_space(4.0);
                }
                UpdateUiState::Downloading(_) => {
                    if let Some(job) = &self.download_job {
                        theme::progress_row(ui, &p, &job.progress, false);
                    }
                }
                UpdateUiState::Ready { info, path } => {
                    ui.horizontal(|ui| {
                        theme::dot(ui, p.green);
                        ui.label(RichText::new(format!("SysCleanX {} is ready to install.", info.version)).size(13.0));
                        if pill_sized(ui, &p, "Run installer", Kind::Primary, true, 28.0, 12.5).clicked() {
                            if let Err(e) = updater::launch_installer(&path) {
                                shared.error(e);
                            } else {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    });
                    ui.add_space(4.0);
                }
                UpdateUiState::Error(msg) => {
                    ui.horizontal(|ui| {
                        icons::draw(ui, Icon::Warning, 13.0, p.amber);
                        ui.label(RichText::new(msg).size(12.5).color(p.amber));
                    });
                    ui.add_space(4.0);
                }
            }

            let (changed, lbl) = theme::toggle_row(
                ui,
                &p,
                &mut shared.settings.check_updates_on_startup,
                "Check for updates on app startup",
                true,
            );
            lbl.on_hover_text("Off by default to keep SysCleanX 100% offline unless you ask.");
            if changed {
                shared.save();
            }
        });
        ui.add_space(12.0);
    }
}
