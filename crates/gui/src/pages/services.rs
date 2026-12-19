use crate::icons::{self, Icon};
use crate::job::{take, Job};
use crate::shared::Shared;
use crate::theme::{
    self, badge, card, dot, figure, lock_badge, mono, muted, pill, pill_sized, secondary, semibold, Kind, Palette,
};
use eframe::egui::collapsing_header::CollapsingState;
use eframe::egui::{self, Align, Color32, Id, Layout, Margin, RichText, Sense, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};
use std::collections::HashMap;
use std::path::PathBuf;
use syscleanx_core::services::{
    self, ApplyOutcome, BackupSummary, ProfileEntry, ProfileSummary, SafetyLevel, ServiceInfo, ServicePreset,
    ServiceStatus, StartType,
};
use syscleanx_core::{format_bytes, settings, sys};

struct OptimizeGroup {
    id: &'static str,
    title: &'static str,
    blurb: &'static str,
    tags: &'static [&'static str],
}

const OPTIMIZE_GROUPS: &[OptimizeGroup] = &[
    OptimizeGroup {
        id: "telemetry",
        title: "Telemetry & Diagnostics",
        blurb: "Usage tracking, error reporting, and retail demo services",
        tags: &["Telemetry"],
    },
    OptimizeGroup {
        id: "gaming",
        title: "Xbox & Gaming Services",
        blurb: "Xbox Live sign-in, cloud saves, and Game Bar helpers",
        tags: &["Gaming"],
    },
    OptimizeGroup {
        id: "apps",
        title: "Apps & Cross-Device Sync",
        blurb: "Offline maps, Phone Link, sync host, and optional Windows apps",
        tags: &["Apps"],
    },
    OptimizeGroup {
        id: "print",
        title: "Printing, Scanning & Sensors",
        blurb: "Print Spooler, Fax, scanners, smart cards, and sensors",
        tags: &["Print"],
    },
    OptimizeGroup {
        id: "hardware",
        title: "Bluetooth & Hardware Helpers",
        blurb: "Bluetooth devices, biometrics, and hardware services",
        tags: &["Hardware"],
    },
    OptimizeGroup {
        id: "network",
        title: "Remote Access & Sharing",
        blurb: "Remote Registry, Remote Desktop, and legacy peer sharing",
        tags: &["Network"],
    },
    OptimizeGroup {
        id: "extras",
        title: "Background System Extras",
        blurb: "Offline files, Hyper-V guest agents, and optional system extras",
        tags: &["Storage", "Core"],
    },
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusFilter {
    All,
    Running,
    Modified,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Safety,
    Name,
    Ram,
    Status,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OptimizePreset {
    Safe,
    Recommended,
    Custom,
}

pub struct ServicesPage {
    services: Vec<ServiceInfo>,
    /// Queued start-type targets keyed by lowercase live service name.
    queued: HashMap<String, StartType>,
    active_preset: Option<ServicePreset>,
    opt_preset: OptimizePreset,
    initialized_preset: bool,
    expert_mode: bool,
    search: String,
    status_filter: StatusFilter,
    sort_by: SortBy,
    /// Open inline detail row in Optimize view (service name).
    expanded_detail: Option<String>,
    /// Selected service for the on-demand Inspector drawer in All services view.
    selected_name: Option<String>,
    loaded: bool,
    load_job: Option<Job<Result<Vec<ServiceInfo>, String>>>,
    apply_job: Option<Job<Result<ApplyOutcome, String>>>,
    action_job: Option<Job<Result<String, String>>>,
    confirm_apply: bool,
    show_rollback: bool,
    backups: Vec<BackupSummary>,
    show_profiles: bool,
    profiles: Vec<ProfileSummary>,
    profile_name: String,
}

fn safety_color(p: &Palette, level: SafetyLevel) -> Color32 {
    match level {
        SafetyLevel::Safe => p.dot_safe,
        SafetyLevel::Conditional => p.dot_mid,
        SafetyLevel::Caution => p.dot_high,
        SafetyLevel::Critical => p.red,
    }
}

/// Curated optimization target for the simple Optimize view.
/// Returns `Some(target)` for non-locked Safe/Conditional services that can be
/// meaningfully reduced from their current startup type.
fn optimize_target(svc: &ServiceInfo) -> Option<StartType> {
    if svc.locked || !matches!(svc.safety, SafetyLevel::Safe | SafetyLevel::Conditional) {
        return None;
    }
    for t in [svc.presets.recommended, svc.presets.extreme] {
        if matches!(t, StartType::Disabled | StartType::Manual) && t != svc.start_type {
            return Some(t);
        }
    }
    None
}

impl ServicesPage {
    pub fn new() -> Self {
        ServicesPage {
            services: Vec::new(),
            queued: HashMap::new(),
            active_preset: None,
            opt_preset: OptimizePreset::Recommended,
            initialized_preset: false,
            expert_mode: false,
            search: String::new(),
            status_filter: StatusFilter::All,
            sort_by: SortBy::Safety,
            expanded_detail: None,
            selected_name: None,
            loaded: false,
            load_job: None,
            apply_job: None,
            action_job: None,
            confirm_apply: false,
            show_rollback: false,
            backups: Vec::new(),
            show_profiles: false,
            profiles: Vec::new(),
            profile_name: String::new(),
        }
    }

    #[cfg(debug_assertions)]
    pub fn demo(&mut self) {
        use syscleanx_core::services::{merge_service, RawLiveService, ServiceCatalog};
        self.loaded = true;
        self.initialized_preset = true;
        let cat = ServiceCatalog::load();
        let samples = [
            // Telemetry & Diagnostics
            ("DiagTrack", "Connected User Experiences and Telemetry", ServiceStatus::Running, StartType::Automatic, 4128, 38 << 20, r"C:\WINDOWS\System32\svchost.exe -k utcsvc", vec!["RpcSs"], vec![]),
            ("dmwappushservice", "WAP Push Message Routing Service", ServiceStatus::Running, StartType::Automatic, 4412, 14 << 20, r"C:\WINDOWS\System32\svchost.exe -k netsvcs -p", vec!["RpcSs"], vec![]),
            ("WerSvc", "Windows Error Reporting Service", ServiceStatus::Stopped, StartType::Manual, 0, 0, r"C:\WINDOWS\System32\svchost.exe -k WerSvcGroup", vec![], vec![]),
            ("RetailDemo", "Retail Demo Service", ServiceStatus::Stopped, StartType::Manual, 0, 0, r"C:\WINDOWS\System32\svchost.exe -k rdxgroup", vec![], vec![]),
            // Xbox & Gaming
            ("XblAuthManager", "Xbox Live Auth Manager", ServiceStatus::Running, StartType::Automatic, 5210, 18 << 20, r"C:\WINDOWS\System32\svchost.exe -k netsvcs -p", vec![], vec![]),
            ("XblGameSave", "Xbox Live Game Save", ServiceStatus::Running, StartType::Automatic, 5340, 14 << 20, r"C:\WINDOWS\System32\svchost.exe -k netsvcs -p", vec![], vec![]),
            ("XboxNetApiSvc", "Xbox Live Networking Service", ServiceStatus::Stopped, StartType::Manual, 0, 0, r"C:\WINDOWS\System32\svchost.exe -k netsvcs -p", vec![], vec![]),
            // Apps & Sync
            ("MapsBroker", "Downloaded Maps Manager", ServiceStatus::Running, StartType::AutomaticDelayed, 3910, 19 << 20, r"C:\WINDOWS\System32\svchost.exe -k NetworkService", vec!["RpcSs"], vec![]),
            ("CDPUserSvc_4a2f1", "Connected Devices Platform User Service", ServiceStatus::Running, StartType::Automatic, 6912, 24 << 20, r"C:\WINDOWS\system32\svchost.exe -k UnistackSvcGroup", vec!["CDPSvc"], vec![]),
            ("PushToInstall", "Windows PushToInstall Service", ServiceStatus::Stopped, StartType::Manual, 0, 0, r"C:\WINDOWS\System32\svchost.exe -k netsvcs", vec![], vec![]),
            // Printing & Scanning
            ("Spooler", "Print Spooler", ServiceStatus::Running, StartType::Automatic, 2804, 14 << 20, r"C:\WINDOWS\System32\spoolsv.exe", vec!["RpcSs"], vec!["PrintNotify"]),
            ("Fax", "Fax Service", ServiceStatus::Stopped, StartType::Manual, 0, 0, r"C:\WINDOWS\system32\fxssvc.exe", vec!["RpcSs"], vec![]),
            // Bluetooth & Hardware
            ("bthserv", "Bluetooth Support Service", ServiceStatus::Running, StartType::Manual, 5100, 11 << 20, r"C:\WINDOWS\system32\svchost.exe -k LocalService -p", vec!["RpcSs"], vec!["BTAGService"]),
            // Remote Access & Sharing
            ("RemoteRegistry", "Remote Registry", ServiceStatus::Stopped, StartType::Manual, 0, 0, r"C:\WINDOWS\system32\svchost.exe -k localService -p", vec!["RpcSs"], vec![]),
            ("TermService", "Remote Desktop Services", ServiceStatus::Stopped, StartType::Manual, 0, 0, r"C:\WINDOWS\System32\svchost.exe -k NetworkService", vec!["RpcSs"], vec![]),
            // System & third-party (shown in All services)
            ("NVDisplay.ContainerLocalSystem", "NVIDIA Display Container LS", ServiceStatus::Running, StartType::Automatic, 1940, 54 << 20, r"C:\Program Files\NVIDIA Corporation\Display.NvContainer\NVDisplay.Container.exe", vec![], vec![]),
            ("wuauserv", "Windows Update", ServiceStatus::Stopped, StartType::Manual, 0, 0, r"C:\WINDOWS\system32\svchost.exe -k netsvcs -p", vec!["RpcSs"], vec!["UsoSvc"]),
            ("WinDefend", "Microsoft Defender Antivirus Service", ServiceStatus::Running, StartType::Automatic, 3600, 148 << 20, r"C:\ProgramData\Microsoft\Windows Defender\Platform\MsMpEng.exe", vec!["RpcSs"], vec!["WdNisSvc"]),
        ];
        self.services = samples
            .into_iter()
            .map(|(name, disp, status, start, pid, ram, path, deps, dep_by)| {
                merge_service(
                    RawLiveService {
                        name: name.into(),
                        display_name: disp.into(),
                        status,
                        start_type: start,
                        pid,
                        ram_bytes: ram,
                        binary_path: path.into(),
                        native_description: String::new(),
                        depends_on: deps.into_iter().map(String::from).collect(),
                        dependents: dep_by.into_iter().map(String::from).collect(),
                    },
                    &cat,
                )
            })
            .collect();
        self.apply_preset(ServicePreset::Recommended);
        self.selected_name = None;
    }

    fn reload(&mut self, ctx: &egui::Context) {
        self.load_job = Some(Job::spawn(ctx, |p| {
            p.set_label("Scanning Windows services…");
            services::list_services()
        }));
    }

    fn busy(&self) -> bool {
        self.load_job.is_some() || self.apply_job.is_some() || self.action_job.is_some()
    }

    fn apply_safe_optimize(&mut self) {
        self.queued.clear();
        self.active_preset = None;
        self.opt_preset = OptimizePreset::Safe;
        for s in &self.services {
            if s.safety == SafetyLevel::Safe {
                if let Some(target) = s.preset_target(ServicePreset::Recommended) {
                    if services::can_edit(s, self.expert_mode).is_ok() {
                        self.queued.insert(s.name.to_ascii_lowercase(), target);
                    }
                }
            }
        }
    }

    fn apply_preset(&mut self, preset: ServicePreset) {
        self.queued.clear();
        self.active_preset = Some(preset);
        self.opt_preset = match preset {
            ServicePreset::Recommended => OptimizePreset::Recommended,
            _ => OptimizePreset::Custom,
        };
        for s in &self.services {
            if let Some(target) = s.preset_target(preset) {
                if services::can_edit(s, self.expert_mode).is_ok() {
                    self.queued.insert(s.name.to_ascii_lowercase(), target);
                }
            }
        }
    }

    fn set_target(&mut self, svc: &ServiceInfo, target: StartType) {
        let key = svc.name.to_ascii_lowercase();
        if matches!(target, StartType::KeepCurrent | StartType::Unknown) || target == svc.start_type {
            self.queued.remove(&key);
        } else {
            self.queued.insert(key, target);
        }
        self.active_preset = None;
        self.opt_preset = OptimizePreset::Custom;
    }

    fn set_optimized(&mut self, svc: &ServiceInfo, on: bool) {
        let key = svc.name.to_ascii_lowercase();
        if on {
            if let Some(target) = optimize_target(svc) {
                if services::can_edit(svc, self.expert_mode).is_ok() {
                    self.queued.insert(key, target);
                }
            }
        } else {
            self.queued.remove(&key);
        }
        self.active_preset = None;
        self.opt_preset = OptimizePreset::Custom;
    }

    fn queued_changes(&self) -> Vec<(ServiceInfo, StartType)> {
        self.services
            .iter()
            .filter_map(|s| {
                let target = *self.queued.get(&s.name.to_ascii_lowercase())?;
                (target != s.start_type).then(|| (s.clone(), target))
            })
            .collect()
    }

    fn queue_summary(&self) -> String {
        let changes = self.queued_changes();
        if changes.is_empty() {
            return String::new();
        }
        let mut disable = 0usize;
        let mut manual = 0usize;
        let mut auto = 0usize;
        for (_, t) in &changes {
            match t {
                StartType::Disabled => disable += 1,
                StartType::Manual => manual += 1,
                StartType::Automatic | StartType::AutomaticDelayed => auto += 1,
                _ => {}
            }
        }
        let mut parts = Vec::new();
        if disable > 0 {
            parts.push(format!("{disable} Disable"));
        }
        if manual > 0 {
            parts.push(format!("{manual} Manual"));
        }
        if auto > 0 {
            parts.push(format!("{auto} Automatic"));
        }
        format!("{} queued ({})", changes.len(), parts.join(", "))
    }

    fn curated_indices(&self, group: &OptimizeGroup) -> Vec<usize> {
        let mut out: Vec<usize> = (0..self.services.len())
            .filter(|&i| {
                let s = &self.services[i];
                let in_group = group.tags.iter().any(|t| s.tag.eq_ignore_ascii_case(t));
                if !in_group {
                    return false;
                }
                let is_queued = self.queued.contains_key(&s.name.to_ascii_lowercase());
                optimize_target(s).is_some() || (is_queued && !s.locked && matches!(s.safety, SafetyLevel::Safe | SafetyLevel::Conditional))
            })
            .collect();
        out.sort_by(|&a, &b| {
            let sa = &self.services[a];
            let sb = &self.services[b];
            sa.safety
                .cmp(&sb.safety)
                .then_with(|| sb.ram_bytes.cmp(&sa.ram_bytes))
                .then_with(|| sa.display_name.to_ascii_lowercase().cmp(&sb.display_name.to_ascii_lowercase()))
        });
        out
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let q = self.search.trim().to_ascii_lowercase();
        let mut idx: Vec<usize> = (0..self.services.len())
            .filter(|&i| {
                let s = &self.services[i];
                let key = s.name.to_ascii_lowercase();
                let is_mod = self.queued.contains_key(&key);
                let status_ok = match self.status_filter {
                    StatusFilter::All => true,
                    StatusFilter::Running => s.status == ServiceStatus::Running,
                    StatusFilter::Modified => is_mod,
                };
                if !status_ok {
                    return false;
                }
                if !q.is_empty() {
                    let hay = format!(
                        "{} {} {} {} {} {}",
                        s.name, s.display_name, s.binary_path, s.plain_english_role, s.native_description, s.tag
                    )
                    .to_ascii_lowercase();
                    if !hay.contains(&q) {
                        return false;
                    }
                }
                true
            })
            .collect();

        idx.sort_by(|&a, &b| {
            let sa = &self.services[a];
            let sb = &self.services[b];
            match self.sort_by {
                SortBy::Safety => sa
                    .safety
                    .cmp(&sb.safety)
                    .then_with(|| sa.locked.cmp(&sb.locked))
                    .then_with(|| sa.display_name.to_ascii_lowercase().cmp(&sb.display_name.to_ascii_lowercase())),
                SortBy::Name => sa
                    .display_name
                    .to_ascii_lowercase()
                    .cmp(&sb.display_name.to_ascii_lowercase()),
                SortBy::Ram => sb
                    .ram_bytes
                    .cmp(&sa.ram_bytes)
                    .then_with(|| sa.display_name.to_ascii_lowercase().cmp(&sb.display_name.to_ascii_lowercase())),
                SortBy::Status => sa
                    .status
                    .cmp(&sb.status)
                    .then_with(|| sa.display_name.to_ascii_lowercase().cmp(&sb.display_name.to_ascii_lowercase())),
            }
        });
        idx
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared, tab: &mut usize) {
        let ctx = ui.ctx().clone();

        if !self.loaded {
            self.loaded = true;
            self.reload(&ctx);
        }

        if let Some(res) = take(&mut self.load_job) {
            match res {
                Ok(Ok(list)) => {
                    self.services = list;
                    let live_map: HashMap<String, StartType> = self
                        .services
                        .iter()
                        .map(|s| (s.name.to_ascii_lowercase(), s.start_type))
                        .collect();
                    self.queued.retain(|k, t| live_map.get(k).is_some_and(|cur| cur != t));
                    if !self.initialized_preset {
                        self.initialized_preset = true;
                        self.apply_preset(ServicePreset::Recommended);
                    }
                }
                Ok(Err(e)) | Err(e) => shared.error(e),
            }
        }
        if let Some(res) = take(&mut self.apply_job) {
            match res {
                Ok(Ok(outcome)) => {
                    if outcome.errors.is_empty() {
                        let mut msg = format!("Updated {} service(s).", outcome.applied);
                        if outcome.registry_fallbacks > 0 {
                            msg.push_str(&format!(" ({} via registry fallback)", outcome.registry_fallbacks));
                        }
                        if outcome.backup_path.is_some() {
                            msg.push_str(" Snapshot backup saved.");
                        }
                        shared.notify(msg);
                    } else {
                        let detail = outcome
                            .errors
                            .iter()
                            .take(4)
                            .map(|(n, e)| format!("{n}: {e}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        shared.error(format!("Updated {}, {} failed:\n{detail}", outcome.applied, outcome.errors.len()));
                    }
                    self.queued.clear();
                    self.active_preset = None;
                    self.opt_preset = OptimizePreset::Custom;
                    self.reload(&ctx);
                }
                Ok(Err(e)) | Err(e) => shared.error(e),
            }
        }
        if let Some(res) = take(&mut self.action_job) {
            match res {
                Ok(Ok(msg)) => {
                    shared.notify(msg);
                    self.reload(&ctx);
                }
                Ok(Err(e)) | Err(e) => shared.error(e),
            }
        }

        if *tab == 0 {
            self.optimize_ui(ui, shared, tab);
        } else {
            self.all_services_ui(ui, shared);
        }

        self.modals(&ctx, shared);
    }

    // -----------------------------------------------------------------------
    // Tab 0: Optimize (Clean-style hero card + collapsible curated groups)
    // -----------------------------------------------------------------------
    fn optimize_ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared, tab: &mut usize) {
        let ctx = ui.ctx().clone();
        let p = shared.pal;
        let busy = self.busy();
        let can_change = shared.admin && !busy;

        let groups_data: Vec<(&OptimizeGroup, Vec<usize>)> = OPTIMIZE_GROUPS
            .iter()
            .filter_map(|g| {
                let ids = self.curated_indices(g);
                (!ids.is_empty()).then_some((g, ids))
            })
            .collect();

        let curated_total: usize = groups_data.iter().map(|(_, ids)| ids.len()).sum();
        let queued_changes = self.queued_changes();
        let queued_count = queued_changes.len();
        let queued_ram: u64 = queued_changes.iter().map(|(s, _)| s.ram_bytes).sum();
        let hidden_count = self.services.len().saturating_sub(curated_total);

        // Clean-style Hero Card
        card(&p).inner_margin(Margin::symmetric(20, 15)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if self.load_job.is_some() {
                        ui.label(RichText::new("Scanning services…").font(semibold(26.0)).color(p.text));
                        ui.label(secondary(&p, "Reading live Windows services and startup types"));
                    } else if self.apply_job.is_some() {
                        ui.label(RichText::new("Optimizing services…").font(semibold(26.0)).color(p.text));
                        ui.label(secondary(&p, "Saving a full backup snapshot before applying changes"));
                    } else if curated_total == 0 && !self.services.is_empty() {
                        ui.label(RichText::new("All optimized").font(semibold(28.0)).color(p.text));
                        ui.label(secondary(&p, "No unnecessary background services left to pause"));
                    } else if self.services.is_empty() {
                        ui.label(RichText::new("No services found").font(semibold(26.0)).color(p.text));
                        ui.label(secondary(&p, "Windows service enumeration is available on Windows 10/11"));
                    } else {
                        ui.with_layout(Layout::left_to_right(Align::BOTTOM), |ui| {
                            let noun = if queued_count == 1 { "1 service".to_string() } else { format!("{queued_count} services") };
                            ui.label(RichText::new(noun).font(semibold(32.0)).color(p.text));
                            ui.add_space(4.0);
                            let tail = if queued_count > 0 { "ready to optimize" } else { "selected" };
                            ui.label(secondary(&p, tail).size(13.5));
                        });
                        let sub = if queued_ram > 0 {
                            format!(
                                "~{} active RAM · {queued_count} of {curated_total} curated services selected",
                                format_bytes(queued_ram)
                            )
                        } else {
                            format!("{queued_count} of {curated_total} curated services selected")
                        };
                        ui.label(figure(&p, sub, 12.0, false));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cta = if queued_count > 0 {
                        format!("Optimize ({queued_count})")
                    } else {
                        "Optimize".into()
                    };
                    if pill_sized(ui, &p, &cta, Kind::Primary, queued_count > 0 && can_change, 36.0, 13.5).clicked() {
                        self.confirm_apply = true;
                    }
                    if pill_sized(ui, &p, "Rollback", Kind::Secondary, !busy, 36.0, 13.0)
                        .on_hover_text("Restore a previously saved snapshot of Windows services")
                        .clicked()
                    {
                        self.backups = services::list_backups();
                        self.show_rollback = true;
                    }
                });
            });

            if let Some(pr) = self
                .load_job
                .as_ref()
                .map(|j| j.progress.clone())
                .or_else(|| self.apply_job.as_ref().map(|j| j.progress.clone()))
            {
                ui.add_space(12.0);
                theme::progress_row(ui, &p, &pr, false);
            }

            ui.add_space(10.0);
            theme::hairline(ui, &p);
            ui.add_space(8.0);

            theme::toolbar(ui, |ui| {
                let preset_idx = match self.opt_preset {
                    OptimizePreset::Safe => 0,
                    OptimizePreset::Recommended => 1,
                    OptimizePreset::Custom => 2,
                };
                ui.add_enabled_ui(!busy, |ui| {
                    if let Some(i) = theme::segmented(ui, &p, "svc-opt-preset", &["Safe", "Recommended", "Custom"], Some(preset_idx)) {
                        match i {
                            0 => self.apply_safe_optimize(),
                            1 => self.apply_preset(ServicePreset::Recommended),
                            _ => {
                                self.opt_preset = OptimizePreset::Custom;
                                for g in OPTIMIZE_GROUPS {
                                    let mut s = CollapsingState::load_with_default_open(&ctx, Id::unique(("svc-group", g.id)), false);
                                    s.set_open(true);
                                    s.store(&ctx);
                                }
                            }
                        }
                    }
                });
                if queued_count > 0 && pill_sized(ui, &p, "Clear", Kind::Ghost, !busy, 28.0, 12.5).clicked() {
                    self.queued.clear();
                    self.active_preset = None;
                    self.opt_preset = OptimizePreset::Custom;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::icon_button(ui, &p, Icon::Refresh, !busy, "Rescan Windows services").clicked() {
                        self.reload(&ctx);
                    }
                    ui.add_space(2.0);
                    let note = if shared.admin {
                        "Automatic backup saved before every change"
                    } else {
                        "Administrator rights required to apply changes"
                    };
                    ui.label(muted(&p, note).size(12.0));
                });
            });
        });

        ui.add_space(12.0);

        // Section header + calm 2-dot legend (mirrors Clean)
        ui.horizontal(|ui| {
            ui.label(RichText::new("What to optimize").font(semibold(13.5)).color(p.secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("Optional").size(12.0).color(p.muted));
                dot(ui, p.dot_mid);
                ui.add_space(8.0);
                ui.label(RichText::new("Safe").size(12.0).color(p.muted));
                dot(ui, p.dot_safe);
            });
        });
        ui.add_space(6.0);

        let mut group_toggles: Vec<(Vec<usize>, bool)> = Vec::new();
        let mut item_toggles: Vec<(usize, bool)> = Vec::new();
        let mut detail_toggle: Option<String> = None;
        let mut switch_to_all = false;

        egui::ScrollArea::vertical()
            .id_salt("svc-optimize-scroll")
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                if !groups_data.is_empty() {
                    card(&p).inner_margin(Margin::symmetric(4, 4)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (g_idx, (group, ids)) in groups_data.iter().enumerate() {
                            if g_idx > 0 {
                                theme::hairline(ui, &p);
                            }
                            #[cfg(debug_assertions)]
                            let default_open = g_idx == 0 && std::env::var("SYSCLEANX_DEMO_OPEN").is_ok();
                            #[cfg(not(debug_assertions))]
                            let default_open = false;
                            let mut state = CollapsingState::load_with_default_open(
                                &ctx,
                                Id::unique(("svc-group", group.id)),
                                default_open,
                            );
                            let openness = state.openness(&ctx);

                            let on_count = ids
                                .iter()
                                .filter(|&&i| self.queued.contains_key(&self.services[i].name.to_ascii_lowercase()))
                                .count();
                            let all_on = on_count > 0 && on_count == ids.len();
                            let group_ram: u64 = ids
                                .iter()
                                .filter(|&&i| self.queued.contains_key(&self.services[i].name.to_ascii_lowercase()))
                                .map(|&i| self.services[i].ram_bytes)
                                .sum();

                            let mut group_checked = false;
                            let header = theme::hover_row(ui, &p, 52.0, |ui| {
                                if theme::check(ui, &p, all_on, on_count > 0 && !all_on, !busy).clicked() {
                                    group_checked = true;
                                }
                                ui.add_space(8.0);
                                let text_w = (ui.available_width() - 196.0).max(140.0);
                                ui.allocate_ui_with_layout(Vec2::new(text_w, 38.0), Layout::top_down(Align::Min), |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(RichText::new(group.title).font(semibold(14.0)).color(p.text));
                                    ui.add(
                                        egui::Label::new(
                                            muted(&p, format!("{on_count}/{} · {}", ids.len(), group.blurb)).size(12.0),
                                        )
                                        .truncate(),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    theme::chevron(ui, p.muted, openness);
                                    ui.add_space(4.0);
                                    let share = on_count as f32 / ids.len().max(1) as f32;
                                    theme::mini_bar(ui, &p, share, if on_count > 0 { p.accent } else { p.faint }, 48.0);
                                    ui.add_space(8.0);
                                    let stat = if group_ram > 0 {
                                        format_bytes(group_ram)
                                    } else if on_count > 0 {
                                        format!("{on_count} queued")
                                    } else {
                                        "0 queued".into()
                                    };
                                    ui.label(figure(&p, stat, 12.0, on_count > 0));
                                });
                            });
                            if header.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                state.toggle(ui);
                            }
                            if group_checked {
                                group_toggles.push((ids.clone(), !all_on));
                            }

                            state.show_body_unindented(ui, |ui| {
                                for &idx in ids {
                                    let svc = &self.services[idx];
                                    let key = svc.name.to_ascii_lowercase();
                                    let queued_target = self.queued.get(&key).copied();
                                    let on = queued_target.is_some();
                                    let detail_open = self.expanded_detail.as_deref() == Some(svc.name.as_str());

                                    let mut toggled = false;
                                    let mut details_clicked = false;
                                    let row_resp = theme::hover_row(ui, &p, 48.0, |ui| {
                                        ui.add_space(26.0);
                                        if theme::check(ui, &p, on, false, !busy).clicked() {
                                            toggled = true;
                                        }
                                        ui.add_space(8.0);
                                        let text_w = (ui.available_width() - 236.0).max(160.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(text_w, 38.0),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                ui.horizontal(|ui| {
                                                    let safety_tip = if svc.safety == SafetyLevel::Safe {
                                                        "Safe — no everyday breakage"
                                                    } else {
                                                        "Optional — safe if you don't use this feature"
                                                    };
                                                    dot(ui, safety_color(&p, svc.safety)).on_hover_text(safety_tip);
                                                    let name = RichText::new(&svc.display_name).size(13.5);
                                                    ui.add(
                                                        egui::Label::new(if on { name.color(p.text) } else { name.color(p.secondary) })
                                                            .truncate(),
                                                    );
                                                });
                                                if !svc.plain_english_role.is_empty() {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&svc.plain_english_role).size(12.0).color(p.faint),
                                                        )
                                                        .truncate(),
                                                    );
                                                }
                                            },
                                        );

                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.add_space(6.0);
                                            let lbl = if detail_open { "Hide" } else { "Details" };
                                            if pill_sized(ui, &p, lbl, Kind::Ghost, true, 24.0, 11.5).clicked() {
                                                details_clicked = true;
                                            }
                                            ui.add_space(4.0);
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(118.0, 24.0),
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.set_min_width(118.0);
                                                    if let Some(target) = queued_target {
                                                        badge(
                                                            ui,
                                                            &format!("{} › {}", short_start(svc.start_type), short_start(target)),
                                                            p.accent,
                                                        );
                                                    } else {
                                                        ui.label(muted(&p, short_start(svc.start_type)).size(11.5));
                                                    }
                                                },
                                            );
                                            if svc.ram_bytes > 0 {
                                                ui.add_space(8.0);
                                                ui.label(figure(&p, format_bytes(svc.ram_bytes), 11.5, false));
                                            }
                                        });
                                    });

                                    if toggled {
                                        item_toggles.push((idx, !on));
                                    } else if details_clicked || row_resp.clicked() {
                                        detail_toggle = Some(svc.name.clone());
                                    }

                                    if detail_open {
                                        ui.horizontal(|ui| {
                                            ui.add_space(50.0);
                                            egui::Frame::new()
                                                .fill(p.bg)
                                                .stroke(Stroke::new(1.0, p.border))
                                                .corner_radius(8)
                                                .inner_margin(Margin::symmetric(12, 10))
                                                .show(ui, |ui| {
                                                    ui.set_width((ui.available_width() - 14.0).max(200.0));
                                                    ui.spacing_mut().item_spacing.y = 4.0;
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.label(RichText::new("Impact if changed:").font(semibold(12.0)).color(p.text));
                                                        ui.label(RichText::new(&svc.impact_if_disabled).size(12.0).color(p.secondary));
                                                    });
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.label(RichText::new("When to keep:").font(semibold(12.0)).color(p.text));
                                                        ui.label(RichText::new(&svc.when_to_keep).size(12.0).color(p.secondary));
                                                    });
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} · {} · {}",
                                                            svc.name,
                                                            svc.publisher,
                                                            svc.status.label()
                                                        ))
                                                        .font(mono(11.0))
                                                        .color(p.faint),
                                                    );
                                                });
                                        });
                                        ui.add_space(6.0);
                                    }
                                }
                                ui.add_space(4.0);
                            });
                        }
                    });
                }

                if hidden_count > 0 {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        ui.label(
                            muted(
                                &p,
                                format!("{hidden_count} critical & system services hidden to keep Windows safe."),
                            )
                            .size(12.0),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if pill_sized(ui, &p, "View all services ›", Kind::Ghost, true, 26.0, 12.0).clicked() {
                                switch_to_all = true;
                            }
                        });
                    });
                }
                ui.add_space(12.0);
            });

        for (ids, on) in group_toggles {
            for idx in ids {
                let svc = self.services[idx].clone();
                self.set_optimized(&svc, on);
            }
        }
        for (idx, on) in item_toggles {
            let svc = self.services[idx].clone();
            self.set_optimized(&svc, on);
        }
        if let Some(name) = detail_toggle {
            if self.expanded_detail.as_deref() == Some(name.as_str()) {
                self.expanded_detail = None;
            } else {
                self.expanded_detail = Some(name);
            }
        }
        if switch_to_all {
            *tab = 1;
        }
    }

    // -----------------------------------------------------------------------
    // Tab 1: All services (1-row toolbar + full-width table + on-demand inspector)
    // -----------------------------------------------------------------------
    fn all_services_ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let ctx = ui.ctx().clone();
        let p = shared.pal;
        let busy = self.busy();
        let can_change = shared.admin && !busy;

        // Single clean 32px toolbar row
        let mut chosen_preset: Option<ServicePreset> = None;
        theme::toolbar(ui, |ui| {
            theme::search_input(ui, &p, &mut self.search, "Search all services", 198.0);
            let status_opts = ["All", "Running", "Modified"];
            let status_idx = match self.status_filter {
                StatusFilter::All => 0,
                StatusFilter::Running => 1,
                StatusFilter::Modified => 2,
            };
            if let Some(i) = theme::segmented(ui, &p, "svc-status", &status_opts, Some(status_idx)) {
                self.status_filter = match i {
                    1 => StatusFilter::Running,
                    2 => StatusFilter::Modified,
                    _ => StatusFilter::All,
                };
            }
            ui.add_space(6.0);
            let (changed, lbl) = theme::toggle_row(ui, &p, &mut self.expert_mode, "Expert", !busy);
            lbl.on_hover_text(
                "Unlocks Critical services for editing. Boot, sign-in, security (Defender/Firewall) and Windows Update services remain hard-locked.",
            );
            if changed && !self.expert_mode {
                let critical_keys: Vec<String> = self
                    .services
                    .iter()
                    .filter(|s| s.safety == SafetyLevel::Critical)
                    .map(|s| s.name.to_ascii_lowercase())
                    .collect();
                for k in critical_keys {
                    self.queued.remove(&k);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::toolbar_icon(ui, &p, Icon::Refresh, !busy, "Refresh Windows services").clicked() {
                    self.reload(&ctx);
                }
                if pill(ui, &p, "Profiles", Kind::Secondary, !busy)
                    .on_hover_text("Export or import service configurations in %APPDATA%\\SysCleanX\\profiles")
                    .clicked()
                {
                    self.profiles = services::list_profiles();
                    self.show_profiles = true;
                }
                let preset_btn = pill(ui, &p, "Presets ▾", Kind::Secondary, !busy)
                    .on_hover_text("Apply a curated preset across all services");
                egui::Popup::menu(&preset_btn).show(|ui| {
                    ui.set_min_width(196.0);
                    for (preset, desc) in [
                        (ServicePreset::Recommended, "Balanced daily optimization"),
                        (ServicePreset::Extreme, "Aggressive background reduction"),
                        (ServicePreset::Barebones, "Minimal services (advanced)"),
                        (ServicePreset::WindowsStock, "Restore Windows default types"),
                    ] {
                        let resp = ui.button(RichText::new(preset.label()).font(semibold(12.5)).color(p.text));
                        if resp.on_hover_text(desc).clicked() {
                            chosen_preset = Some(preset);
                            ui.close();
                        }
                    }
                });
            });
        });

        if let Some(preset) = chosen_preset {
            self.apply_preset(preset);
        }

        // Progress bar when loading / applying / starting / stopping
        let progress = self
            .load_job
            .as_ref()
            .map(|j| j.progress.clone())
            .or_else(|| self.apply_job.as_ref().map(|j| j.progress.clone()))
            .or_else(|| self.action_job.as_ref().map(|j| j.progress.clone()));
        if let Some(pr) = progress {
            ui.add_space(4.0);
            theme::progress_row(ui, &p, &pr, false);
        }

        if !shared.admin {
            ui.add_space(4.0);
            ui.label(muted(&p, "Administrator rights are required to change Windows services.").size(12.5));
        }

        ui.add_space(8.0);

        let filtered = self.filtered_indices();
        let shown_count = filtered.len();
        let total_count = self.services.len();

        let footer_h = 56.0;
        let body_h = (ui.available_height() - footer_h - 8.0).max(200.0);

        let mut target_updates: Vec<(usize, StartType)> = Vec::new();
        let mut clicked_row: Option<String> = None;
        let mut live_action: Option<(String, String, bool)> = None;
        let mut close_inspector = false;
        let mut next_sort: Option<SortBy> = None;

        let inspector_svc = self.selected_name.as_ref().and_then(|sel| {
            self.services
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(sel))
                .cloned()
        });

        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), body_h),
            Layout::left_to_right(Align::Min),
            |ui| {
                let inspector_w = if inspector_svc.is_some() { 268.0 } else { 0.0 };
                let table_w = (ui.available_width() - if inspector_w > 0.0 { inspector_w + 10.0 } else { 0.0 }).max(380.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(table_w, body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        card(&p).inner_margin(Margin::same(6)).show(ui, |ui| {
                            ui.set_width(table_w - 14.0);
                            ui.set_min_height(body_h - 14.0);
                            if self.services.is_empty() && !busy {
                                ui.centered_and_justified(|ui| {
                                    ui.label(muted(&p, "No Windows services were found on this platform."));
                                });
                                return;
                            }
                            let expert = self.expert_mode;
                            let cur_sort = self.sort_by;
                            TableBuilder::new(ui)
                                .id_salt("services-table")
                                .resizable(false)
                                .sense(Sense::click())
                                .auto_shrink([false; 2])
                                .max_scroll_height(body_h - 46.0)
                                .cell_layout(Layout::left_to_right(Align::Center))
                                .column(Column::exact(24.0))
                                .column(Column::remainder().at_least(140.0).clip(true))
                                .column(Column::exact(76.0))
                                .column(Column::exact(62.0))
                                .column(Column::exact(78.0))
                                .column(Column::exact(108.0))
                                .header(28.0, |mut h| {
                                    let rule = |ui: &mut egui::Ui| {
                                        let r = ui.max_rect();
                                        ui.painter().line_segment(
                                            [egui::pos2(r.left() - 6.0, r.bottom()), egui::pos2(r.right() + 6.0, r.bottom())],
                                            Stroke::new(1.0, p.border),
                                        );
                                    };
                                    let cols: &[(&str, Option<SortBy>)] = &[
                                        ("", Some(SortBy::Safety)),
                                        ("Service", Some(SortBy::Name)),
                                        ("Status", Some(SortBy::Status)),
                                        ("RAM", Some(SortBy::Ram)),
                                        ("Current", None),
                                        ("Target", None),
                                    ];
                                    for &(title, sort_key) in cols {
                                        h.col(|ui| {
                                            rule(ui);
                                            if title.is_empty() {
                                                return;
                                            }
                                            if let Some(sk) = sort_key {
                                                let active = cur_sort == sk;
                                                let text = if active { format!("{title} ↓") } else { title.to_string() };
                                                let col = if active { p.text } else { p.muted };
                                                let resp = ui
                                                    .add(
                                                        egui::Label::new(RichText::new(text).font(semibold(11.5)).color(col))
                                                            .sense(Sense::click()),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(if active { "Click to sort by Safety" } else { "Click to sort" });
                                                if resp.clicked() {
                                                    next_sort = Some(if active { SortBy::Safety } else { sk });
                                                }
                                            } else {
                                                ui.label(RichText::new(title).font(semibold(11.5)).color(p.muted));
                                            }
                                        });
                                    }
                                })
                                .body(|body| {
                                    body.rows(42.0, filtered.len(), |mut row| {
                                        let idx = filtered[row.index()];
                                        let svc = &self.services[idx];
                                        let key = svc.name.to_ascii_lowercase();
                                        let is_sel = self
                                            .selected_name
                                            .as_deref()
                                            .is_some_and(|s| s.eq_ignore_ascii_case(&svc.name));
                                        row.set_selected(is_sel);

                                        let queued_target = self.queued.get(&key).copied();
                                        let edit_allowed = can_change && services::can_edit(svc, expert).is_ok();

                                        row.col(|ui| {
                                            ui.add_space(4.0);
                                            if svc.locked {
                                                icons::draw(ui, Icon::Lock, 12.0, p.muted)
                                                    .on_hover_text("Hard-locked essential Windows service");
                                            } else {
                                                dot(ui, safety_color(&p, svc.safety))
                                                    .on_hover_text(svc.safety.label());
                                            }
                                        });

                                        row.col(|ui| {
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 0.0;
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&svc.display_name)
                                                            .font(semibold(13.0))
                                                            .color(p.text),
                                                    )
                                                    .truncate(),
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(format!("{} · {}", svc.name, svc.tag))
                                                            .size(11.0)
                                                            .color(p.muted),
                                                    )
                                                    .truncate(),
                                                );
                                            });
                                        });

                                        row.col(|ui| {
                                            let col = match svc.status {
                                                ServiceStatus::Running => p.green,
                                                ServiceStatus::Paused | ServiceStatus::Pending => p.amber,
                                                _ => p.faint,
                                            };
                                            dot(ui, col);
                                            ui.label(
                                                RichText::new(svc.status.label())
                                                    .size(11.5)
                                                    .color(if svc.status == ServiceStatus::Running { p.text } else { p.muted }),
                                            );
                                        });

                                        row.col(|ui| {
                                            let txt = if svc.ram_bytes > 0 {
                                                format_bytes(svc.ram_bytes)
                                            } else {
                                                "—".into()
                                            };
                                            ui.label(figure(&p, txt, 11.5, false));
                                        });

                                        row.col(|ui| {
                                            ui.label(muted(&p, short_start(svc.start_type)).size(11.5))
                                                .on_hover_text(svc.start_type.label());
                                        });

                                        row.col(|ui| {
                                            let current_choice = queued_target.unwrap_or(StartType::KeepCurrent);
                                            let label = if let Some(t) = queued_target {
                                                RichText::new(short_start(t)).color(p.accent).font(semibold(11.5))
                                            } else if svc.locked {
                                                RichText::new("Locked").color(p.faint).size(11.5)
                                            } else {
                                                RichText::new("Keep").color(p.muted).size(11.5)
                                            };
                                            ui.add_enabled_ui(edit_allowed, |ui| {
                                                let mut chosen = current_choice;
                                                let combo = egui::ComboBox::from_id_salt(("svc-t", &svc.name))
                                                    .width(98.0)
                                                    .selected_text(label)
                                                    .show_ui(ui, |ui| {
                                                        ui.selectable_value(&mut chosen, StartType::KeepCurrent, "Keep current");
                                                        for &opt in StartType::editable_choices() {
                                                            ui.selectable_value(&mut chosen, opt, opt.label());
                                                        }
                                                    });
                                                if chosen != current_choice {
                                                    target_updates.push((idx, chosen));
                                                }
                                                if !edit_allowed {
                                                    let hint = if svc.locked {
                                                        "Hard-locked to protect boot, security, and Windows Update."
                                                    } else if svc.safety == SafetyLevel::Critical && !expert {
                                                        "Critical service — enable Expert to modify."
                                                    } else {
                                                        "Administrator rights required."
                                                    };
                                                    combo.response.on_disabled_hover_text(hint);
                                                }
                                            });
                                        });

                                        if row.response().clicked() {
                                            clicked_row = Some(svc.name.clone());
                                        }
                                    });
                                });
                        });
                    },
                );

                // On-demand Inspector side drawer (only opens when a row is clicked)
                if let Some(svc) = &inspector_svc {
                    ui.add_space(10.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(inspector_w, body_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            card(&p).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
                                ui.set_width(inspector_w - 28.0);
                                ui.set_min_height(body_h - 26.0);
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(&svc.display_name).font(semibold(14.5)))
                                            .wrap(),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                        if theme::icon_button(ui, &p, Icon::Close, true, "Close inspector").clicked() {
                                            close_inspector = true;
                                        }
                                    });
                                });
                                let sub = if svc.is_per_user && svc.template_name != svc.name {
                                    format!("{} (template: {})", svc.name, svc.template_name)
                                } else {
                                    svc.name.clone()
                                };
                                ui.label(RichText::new(sub).font(mono(11.0)).color(p.muted));
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, svc.safety.label(), safety_color(&p, svc.safety));
                                    badge(ui, &svc.tag, p.muted);
                                    if svc.locked {
                                        lock_badge(ui, "Locked", p.red);
                                    }
                                });

                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let can_start = can_change
                                        && svc.status != ServiceStatus::Running
                                        && svc.start_type != StartType::Disabled;
                                    let can_stop = can_change && !svc.locked && svc.status == ServiceStatus::Running;
                                    if pill_sized(ui, &p, "Start", Kind::Secondary, can_start, 26.0, 12.0).clicked() {
                                        live_action = Some((svc.name.clone(), svc.display_name.clone(), true));
                                    }
                                    if pill_sized(ui, &p, "Stop", Kind::Secondary, can_stop, 26.0, 12.0).clicked() {
                                        live_action = Some((svc.name.clone(), svc.display_name.clone(), false));
                                    }
                                });

                                ui.add_space(8.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("svc-inspector-scroll")
                                    .auto_shrink([false; 2])
                                    .max_height((body_h - 160.0).max(100.0))
                                    .show(ui, |ui| {
                                        inspector_section(ui, &p, "What it does", &svc.plain_english_role);
                                        inspector_section(ui, &p, "Impact if disabled", &svc.impact_if_disabled);
                                        inspector_section(ui, &p, "When to keep", &svc.when_to_keep);

                                        ui.add_space(4.0);
                                        ui.label(RichText::new("Dependencies").font(semibold(12.0)).color(p.text));
                                        let deps = if svc.depends_on.is_empty() {
                                            "None".into()
                                        } else {
                                            svc.depends_on.join(", ")
                                        };
                                        let dep_by = if svc.dependents.is_empty() {
                                            "None".into()
                                        } else {
                                            svc.dependents.join(", ")
                                        };
                                        ui.label(muted(&p, format!("Depends on: {deps}")).size(11.5));
                                        ui.label(muted(&p, format!("Needed by: {dep_by}")).size(11.5));

                                        ui.add_space(8.0);
                                        ui.label(RichText::new("Details").font(semibold(12.0)).color(p.text));
                                        ui.label(muted(&p, format!("Publisher: {}", svc.publisher)).size(11.5));
                                        if svc.pid > 0 {
                                            ui.label(
                                                muted(&p, format!("PID: {} · RAM: {}", svc.pid, format_bytes(svc.ram_bytes)))
                                                    .size(11.5),
                                            );
                                        }
                                        if let Some(group) = &svc.svchost_group {
                                            ui.label(muted(&p, format!("svchost: {group}")).size(11.5));
                                        }
                                        if !svc.binary_path.is_empty() {
                                            ui.add_space(4.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&svc.binary_path).size(10.5).monospace().color(p.faint),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                            });
                        },
                    );
                }
            },
        );

        if let Some(sk) = next_sort {
            self.sort_by = sk;
        }
        for (idx, target) in target_updates {
            let svc = self.services[idx].clone();
            self.set_target(&svc, target);
        }
        if let Some(name) = clicked_row {
            if self.selected_name.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(&name)) {
                self.selected_name = None;
            } else {
                self.selected_name = Some(name);
            }
        }
        if close_inspector {
            self.selected_name = None;
        }
        if let Some((svc_name, disp, start)) = live_action {
            self.action_job = Some(Job::spawn(&ctx, move |pr| {
                if start {
                    pr.set_label(format!("Starting {disp}…"));
                    services::start_service_now(&svc_name)?;
                    Ok(format!("Started {disp}."))
                } else {
                    pr.set_label(format!("Stopping {disp}…"));
                    services::stop_service_now(&svc_name)?;
                    Ok(format!("Stopped {disp}."))
                }
            }));
        }

        // Sticky footer bar
        ui.add_space(8.0);
        card(&p).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let summary = self.queue_summary();
            let has_queued = !summary.is_empty();
            ui.horizontal(|ui| {
                if has_queued {
                    ui.label(RichText::new(&summary).font(mono(12.5)).color(p.accent));
                    if pill_sized(ui, &p, "Clear", Kind::Ghost, !busy, 28.0, 12.5).clicked() {
                        self.queued.clear();
                        self.active_preset = None;
                        self.opt_preset = OptimizePreset::Custom;
                    }
                } else {
                    let hint = if self.selected_name.is_some() {
                        format!("Showing {shown_count} of {total_count} services · no pending changes")
                    } else {
                        format!("Showing {shown_count} of {total_count} services · click any row to inspect")
                    };
                    ui.label(figure(&p, hint, 12.0, false));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if pill(ui, &p, "Backup & apply", Kind::Primary, has_queued && can_change).clicked() {
                        self.confirm_apply = true;
                    }
                    if pill(ui, &p, "Rollback", Kind::Secondary, !busy)
                        .on_hover_text("Restore a previously saved snapshot of Windows services")
                        .clicked()
                    {
                        self.backups = services::list_backups();
                        self.show_rollback = true;
                    }
                });
            });
        });
    }

    // -----------------------------------------------------------------------
    // Shared Modals (Confirm Apply, Rollback, Profiles)
    // -----------------------------------------------------------------------
    fn modals(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        let p = shared.pal;
        let can_change = shared.admin && !self.busy();

        if self.confirm_apply {
            let changes = self.queued_changes();
            let mut go = false;
            let mut cancel = false;
            let resp = egui::Modal::new(Id::unique("confirm-services-apply")).show(ctx, |ui| {
                ui.set_width(480.0);
                theme::modal_title(ui, &format!("Apply {} service change(s)?", changes.len()));
                ui.label(
                    muted(
                        &p,
                        "A full snapshot of your current service startup types will be saved to %APPDATA%\\SysCleanX\\backups\\services before anything is changed.",
                    )
                    .size(12.5),
                );
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for (svc, target) in &changes {
                        ui.horizontal(|ui| {
                            dot(ui, safety_color(&p, svc.safety));
                            ui.label(RichText::new(&svc.display_name).font(semibold(13.0)));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(target.label()).color(p.accent).size(12.5));
                                ui.label(muted(&p, format!("{} ›", svc.start_type.label())).size(12.0));
                            });
                        });
                    }
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go = pill(ui, &p, "Backup & apply", Kind::Primary, true).clicked();
                    cancel = pill(ui, &p, "Cancel", Kind::Secondary, true).clicked();
                });
            });
            if go {
                self.confirm_apply = false;
                let all = self.services.clone();
                let expert = self.expert_mode;
                self.apply_job = Some(Job::spawn(ctx, move |pr| {
                    services::apply_changes(&all, &changes, expert, pr)
                }));
            } else if cancel || resp.should_close() {
                self.confirm_apply = false;
            }
        }

        if self.show_rollback {
            let mut close = false;
            let mut restore_path: Option<PathBuf> = None;
            let resp = egui::Modal::new(Id::unique("services-rollback")).show(ctx, |ui| {
                ui.set_width(460.0);
                theme::modal_title(ui, "Rollback services");
                ui.label(muted(&p, "Choose a snapshot saved before a previous apply.").size(12.5));
                ui.add_space(8.0);
                if self.backups.is_empty() {
                    ui.label(muted(&p, "No service backups have been saved yet.").size(13.0));
                } else {
                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                        for b in &self.backups {
                            theme::hover_row(ui, &p, 42.0, |ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&b.created_at).font(semibold(13.0)));
                                    ui.label(muted(&p, format!("{} services  ·  {}", b.service_count, b.file_name)).size(11.5));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if pill_sized(ui, &p, "Restore", Kind::Primary, can_change, 28.0, 12.5).clicked() {
                                        restore_path = Some(b.path.clone());
                                    }
                                });
                            });
                        }
                    });
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if pill_sized(ui, &p, "Open folder", Kind::Ghost, true, 30.0, 12.5).clicked() {
                        let _ = std::fs::create_dir_all(settings::service_backups_dir());
                        sys::open(&settings::service_backups_dir());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = pill(ui, &p, "Close", Kind::Secondary, true).clicked();
                    });
                });
            });
            if let Some(path) = restore_path {
                self.show_rollback = false;
                let live = self.services.clone();
                self.apply_job = Some(Job::spawn(ctx, move |pr| {
                    services::restore_backup(&path, &live, pr)
                }));
            } else if close || resp.should_close() {
                self.show_rollback = false;
            }
        }

        if self.show_profiles {
            let mut close = false;
            let mut import_path: Option<PathBuf> = None;
            let mut do_export = false;
            let queued_count = self.queued_changes().len();
            let resp = egui::Modal::new(Id::unique("services-profiles")).show(ctx, |ui| {
                ui.set_width(460.0);
                theme::modal_title(ui, "Service profiles");
                ui.label(muted(&p, "Save or load service target sets from %APPDATA%\\SysCleanX\\profiles.").size(12.5));
                ui.add_space(8.0);

                ui.label(RichText::new("Export current queued targets").font(semibold(13.0)));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.profile_name)
                            .desired_width(260.0)
                            .margin(Margin::symmetric(8, 6))
                            .hint_text("e.g. gaming-minimal"),
                    );
                    if pill_sized(ui, &p, &format!("Export ({queued_count})"), Kind::Primary, queued_count > 0, 30.0, 12.5).clicked() {
                        do_export = true;
                    }
                });

                ui.add_space(12.0);
                ui.label(RichText::new("Saved profiles").font(semibold(13.0)));
                if self.profiles.is_empty() {
                    ui.label(muted(&p, "No saved profiles yet.").size(12.5));
                } else {
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for prof in &self.profiles {
                            theme::hover_row(ui, &p, 40.0, |ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&prof.name).font(semibold(13.0)));
                                    ui.label(muted(&p, format!("{} target(s)  ·  {}", prof.count, prof.created_at)).size(11.5));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if pill_sized(ui, &p, "Load", Kind::Secondary, true, 28.0, 12.5).clicked() {
                                        import_path = Some(prof.path.clone());
                                    }
                                });
                            });
                        }
                    });
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if pill_sized(ui, &p, "Open folder", Kind::Ghost, true, 30.0, 12.5).clicked() {
                        let _ = std::fs::create_dir_all(settings::profiles_dir());
                        sys::open(&settings::profiles_dir());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = pill(ui, &p, "Close", Kind::Secondary, true).clicked();
                    });
                });
            });

            if do_export {
                let entries: Vec<ProfileEntry> = self
                    .queued_changes()
                    .into_iter()
                    .map(|(s, target)| ProfileEntry {
                        service_name: s.template_name,
                        target,
                    })
                    .collect();
                match services::export_profile(&self.profile_name, entries) {
                    Ok(path) => {
                        shared.notify(format!("Saved profile {}.", path.file_name().and_then(|n| n.to_str()).unwrap_or("")));
                        self.profile_name.clear();
                        self.profiles = services::list_profiles();
                    }
                    Err(e) => shared.error(e),
                }
            }
            if let Some(path) = import_path {
                match services::import_profile(&path) {
                    Ok(profile) => {
                        let mut loaded_n = 0usize;
                        let mut skipped_n = 0usize;
                        self.queued.clear();
                        self.active_preset = None;
                        self.opt_preset = OptimizePreset::Custom;
                        for entry in profile.entries {
                            if let Some(svc) = self.services.iter().find(|s| {
                                s.name.eq_ignore_ascii_case(&entry.service_name)
                                    || s.template_name.eq_ignore_ascii_case(&entry.service_name)
                            }) {
                                if services::can_edit(svc, self.expert_mode).is_ok() {
                                    if entry.target != svc.start_type {
                                        self.queued.insert(svc.name.to_ascii_lowercase(), entry.target);
                                        loaded_n += 1;
                                    }
                                } else {
                                    skipped_n += 1;
                                }
                            }
                        }
                        self.show_profiles = false;
                        if skipped_n > 0 {
                            shared.notify(format!(
                                "Loaded profile '{}' ({loaded_n} queued, {skipped_n} locked/critical skipped).",
                                profile.name
                            ));
                        } else {
                            shared.notify(format!("Loaded profile '{}' ({loaded_n} queued).", profile.name));
                        }
                    }
                    Err(e) => shared.error(e),
                }
            } else if close || resp.should_close() {
                self.show_profiles = false;
            }
        }
    }
}

fn short_start(s: StartType) -> &'static str {
    match s {
        StartType::Automatic => "Auto",
        StartType::AutomaticDelayed => "Delayed",
        StartType::Manual => "Manual",
        StartType::Disabled => "Disabled",
        StartType::KeepCurrent => "Keep",
        StartType::Unknown => "Unknown",
    }
}

fn inspector_section(ui: &mut egui::Ui, p: &Palette, heading: &str, body: &str) {
    ui.label(RichText::new(heading).font(semibold(12.5)).color(p.text));
    ui.add(egui::Label::new(RichText::new(body).size(12.0).color(p.secondary)).wrap());
    ui.add_space(6.0);
}
