//! Windows Services Manager engine (three-layer architecture).
//!
//! 1. Live discovery via PowerShell CIM (`Win32_Service`), `Get-Service` dependencies,
//!    process working-set RAM, and registry `DelayedAutostart`.
//! 2. Heuristics for the ~270+ services not in `services.toml`: per-user `_hex` suffix
//!    matching, Microsoft vs. third-party publisher detection, and svchost group parsing.
//! 3. Curated TOML overlay (`services.toml`) with plain-English roles, impacts, presets,
//!    and a hard-locked list (boot/sign-in core, Defender/security, Windows Update) that
//!    is enforced in core even when Expert Mode is enabled.

use crate::progress::Progress;
use crate::settings;
use crate::sys;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const BUILTIN_SERVICES_TOML: &str = include_str!("services.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SafetyLevel {
    Safe,
    Conditional,
    Caution,
    Critical,
}

impl SafetyLevel {
    pub fn label(self) -> &'static str {
        match self {
            SafetyLevel::Safe => "Safe",
            SafetyLevel::Conditional => "Conditional",
            SafetyLevel::Caution => "Caution",
            SafetyLevel::Critical => "Critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StartType {
    Automatic,
    AutomaticDelayed,
    Manual,
    Disabled,
    KeepCurrent,
    Unknown,
}

impl StartType {
    pub fn label(self) -> &'static str {
        match self {
            StartType::Automatic => "Automatic",
            StartType::AutomaticDelayed => "Auto (Delayed)",
            StartType::Manual => "Manual",
            StartType::Disabled => "Disabled",
            StartType::KeepCurrent => "Keep current",
            StartType::Unknown => "Unknown",
        }
    }

    /// Argument for `sc.exe config <name> start= <arg>`.
    pub fn sc_arg(self) -> Option<&'static str> {
        match self {
            StartType::Automatic => Some("auto"),
            StartType::AutomaticDelayed => Some("delayed-auto"),
            StartType::Manual => Some("demand"),
            StartType::Disabled => Some("disabled"),
            StartType::KeepCurrent | StartType::Unknown => None,
        }
    }

    /// Registry `(Start, DelayedAutostart)` values under `HKLM\SYSTEM\CurrentControlSet\Services\<name>`.
    pub fn reg_values(self) -> Option<(u32, u32)> {
        match self {
            StartType::Automatic => Some((2, 0)),
            StartType::AutomaticDelayed => Some((2, 1)),
            StartType::Manual => Some((3, 0)),
            StartType::Disabled => Some((4, 0)),
            StartType::KeepCurrent | StartType::Unknown => None,
        }
    }

    pub fn from_live(start_mode: &str, delayed: bool) -> Self {
        match start_mode.trim().to_ascii_lowercase().as_str() {
            "auto" | "automatic" => {
                if delayed {
                    StartType::AutomaticDelayed
                } else {
                    StartType::Automatic
                }
            }
            "manual" | "demand" => StartType::Manual,
            "disabled" => StartType::Disabled,
            _ => StartType::Unknown,
        }
    }

    pub fn editable_choices() -> &'static [StartType] {
        &[
            StartType::Automatic,
            StartType::AutomaticDelayed,
            StartType::Manual,
            StartType::Disabled,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ServiceStatus {
    Running,
    Paused,
    Pending,
    Stopped,
    Unknown,
}

impl ServiceStatus {
    pub fn label(self) -> &'static str {
        match self {
            ServiceStatus::Running => "Running",
            ServiceStatus::Paused => "Paused",
            ServiceStatus::Pending => "Pending",
            ServiceStatus::Stopped => "Stopped",
            ServiceStatus::Unknown => "Unknown",
        }
    }

    pub fn from_live(state: &str) -> Self {
        match state.trim().to_ascii_lowercase().as_str() {
            "running" => ServiceStatus::Running,
            "stopped" => ServiceStatus::Stopped,
            "paused" => ServiceStatus::Paused,
            s if s.contains("pending") => ServiceStatus::Pending,
            _ => ServiceStatus::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServicePreset {
    Recommended,
    Extreme,
    Barebones,
    WindowsStock,
}

impl ServicePreset {
    pub fn label(self) -> &'static str {
        match self {
            ServicePreset::Recommended => "Recommended",
            ServicePreset::Extreme => "Extreme",
            ServicePreset::Barebones => "Barebones",
            ServicePreset::WindowsStock => "Windows stock",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServicePresets {
    pub default: StartType,
    pub recommended: StartType,
    pub extreme: StartType,
    pub barebones: StartType,
}

impl Default for ServicePresets {
    fn default() -> Self {
        ServicePresets {
            default: StartType::KeepCurrent,
            recommended: StartType::KeepCurrent,
            extreme: StartType::KeepCurrent,
            barebones: StartType::KeepCurrent,
        }
    }
}

impl ServicePresets {
    pub fn for_preset(self, preset: ServicePreset) -> StartType {
        match preset {
            ServicePreset::Recommended => self.recommended,
            ServicePreset::Extreme => self.extreme,
            ServicePreset::Barebones => self.barebones,
            ServicePreset::WindowsStock => self.default,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServiceEntry {
    pub service_name: String,
    pub display_name: String,
    pub tag: String,
    #[serde(default)]
    pub per_user: bool,
    pub plain_english_role: String,
    pub impact_if_disabled: String,
    pub when_to_keep: String,
    pub safety_level: SafetyLevel,
    #[serde(default)]
    pub locked: bool,
    pub presets: ServicePresets,
}

#[derive(Debug, Deserialize)]
struct ServicesFile {
    service: Vec<ServiceEntry>,
}

/// Embedded curated catalog of Windows services.
pub struct ServiceCatalog {
    entries: Vec<ServiceEntry>,
    by_lower: HashMap<String, usize>,
}

impl ServiceCatalog {
    pub fn load() -> Self {
        let parsed: ServicesFile =
            toml::from_str(BUILTIN_SERVICES_TOML).expect("built-in services.toml must be valid TOML");
        let mut by_lower = HashMap::with_capacity(parsed.service.len());
        for (i, entry) in parsed.service.iter().enumerate() {
            by_lower.insert(entry.service_name.to_ascii_lowercase(), i);
        }
        ServiceCatalog {
            entries: parsed.service,
            by_lower,
        }
    }

    pub fn entries(&self) -> &[ServiceEntry] {
        &self.entries
    }

    /// Look up a service by exact name or per-user template name (stripping `_hex`).
    pub fn find(&self, service_name: &str) -> Option<&ServiceEntry> {
        let lower = service_name.to_ascii_lowercase();
        if let Some(&idx) = self.by_lower.get(&lower) {
            return Some(&self.entries[idx]);
        }
        let (base, is_per_user) = strip_per_user_suffix(service_name);
        if is_per_user {
            if let Some(&idx) = self.by_lower.get(&base.to_ascii_lowercase()) {
                return Some(&self.entries[idx]);
            }
        }
        None
    }

    pub fn is_locked(&self, service_name: &str) -> bool {
        self.find(service_name).is_some_and(|e| e.locked)
    }
}

/// Raw live data gathered from Windows before heuristics and overlay merge.
#[derive(Debug, Clone)]
pub struct RawLiveService {
    pub name: String,
    pub display_name: String,
    pub status: ServiceStatus,
    pub start_type: StartType,
    pub pid: u32,
    pub ram_bytes: u64,
    pub binary_path: String,
    pub native_description: String,
    pub depends_on: Vec<String>,
    pub dependents: Vec<String>,
}

/// Fully merged service model shown in the Services page.
#[derive(Debug, Clone)]
pub struct ServiceInfo {
    /// Live SCM service name (e.g. `CDPUserSvc_4a2f1` or `DiagTrack`).
    pub name: String,
    /// Template service name updated when configuring start type (`CDPUserSvc` for per-user services).
    pub template_name: String,
    pub is_per_user: bool,
    pub display_name: String,
    pub status: ServiceStatus,
    pub start_type: StartType,
    pub pid: u32,
    pub ram_bytes: u64,
    pub binary_path: String,
    pub svchost_group: Option<String>,
    pub publisher: String,
    pub native_description: String,
    pub depends_on: Vec<String>,
    pub dependents: Vec<String>,
    pub tag: String,
    pub plain_english_role: String,
    pub impact_if_disabled: String,
    pub when_to_keep: String,
    pub safety: SafetyLevel,
    pub locked: bool,
    pub in_catalog: bool,
    pub presets: ServicePresets,
}

impl ServiceInfo {
    /// Target start type suggested by a preset, or `None` if no change is needed.
    pub fn preset_target(&self, preset: ServicePreset) -> Option<StartType> {
        if self.locked {
            return None;
        }
        let target = self.presets.for_preset(preset);
        if matches!(target, StartType::KeepCurrent | StartType::Unknown) || target == self.start_type {
            None
        } else {
            Some(target)
        }
    }
}

/// Strip Windows per-user session suffix (`_<4..10 hex digits>`), e.g. `CDPUserSvc_3a1f0b`.
pub fn strip_per_user_suffix(name: &str) -> (&str, bool) {
    if let Some((prefix, suffix)) = name.rsplit_once('_') {
        if !prefix.is_empty()
            && (4..=10).contains(&suffix.len())
            && suffix.chars().all(|c| c.is_ascii_hexdigit())
        {
            return (prefix, true);
        }
    }
    (name, false)
}

/// Parse `-k <group>` from a `svchost.exe` command line.
pub fn extract_svchost_group(binary_path: &str) -> Option<String> {
    let lower = binary_path.to_ascii_lowercase();
    if !lower.contains("svchost.exe") {
        return None;
    }
    let parts: Vec<&str> = binary_path.split_whitespace().collect();
    for pair in parts.windows(2) {
        if pair[0].eq_ignore_ascii_case("-k") {
            let group = pair[1].trim_matches('"');
            if !group.is_empty() {
                return Some(group.to_string());
            }
        }
    }
    None
}

/// Heuristic publisher detection from a service binary path.
pub fn infer_publisher(binary_path: &str) -> String {
    let norm = binary_path.replace('/', "\\").to_ascii_lowercase();
    if norm.is_empty()
        || norm.contains("\\windows\\")
        || norm.contains("svchost.exe")
        || norm.contains("\\systemroot\\")
        || norm.contains("\\windows defender\\")
        || norm.contains("\\windowsapps\\microsoft.")
        || norm.contains("\\common files\\microsoft shared\\")
        || norm.contains("\\microsoft\\edge")
        || norm.contains("\\microsoft office\\")
    {
        return "Microsoft Windows".into();
    }
    // Try extracting the vendor directory right under Program Files or ProgramData.
    let unquoted = binary_path.trim().trim_start_matches('"');
    let unquoted = unquoted.split('"').next().unwrap_or(unquoted);
    let clean = unquoted.replace('/', "\\");
    let lower = clean.to_ascii_lowercase();
    for marker in ["\\program files (x86)\\", "\\program files\\", "\\programdata\\"] {
        if let Some(pos) = lower.find(marker) {
            let after = &clean[pos + marker.len()..];
            if let Some(vendor) = after.split('\\').next() {
                let vendor = vendor.trim();
                if !vendor.is_empty() && !vendor.to_ascii_lowercase().ends_with(".exe") {
                    return vendor.to_string();
                }
            }
        }
    }
    "Third-party".into()
}

/// Merge a live Windows service with heuristics and the curated TOML catalog.
pub fn merge_service(live: RawLiveService, catalog: &ServiceCatalog) -> ServiceInfo {
    let (template, is_per_user_live) = strip_per_user_suffix(&live.name);
    let svchost_group = extract_svchost_group(&live.binary_path);
    let publisher = infer_publisher(&live.binary_path);

    if let Some(entry) = catalog.find(&live.name) {
        let is_per_user = is_per_user_live || entry.per_user;
        let template_name = if is_per_user_live {
            template.to_string()
        } else {
            live.name.clone()
        };
        let display_name = if live.display_name.trim().is_empty() {
            entry.display_name.clone()
        } else {
            live.display_name
        };
        return ServiceInfo {
            name: live.name,
            template_name,
            is_per_user,
            display_name,
            status: live.status,
            start_type: live.start_type,
            pid: live.pid,
            ram_bytes: live.ram_bytes,
            binary_path: live.binary_path,
            svchost_group,
            publisher,
            native_description: live.native_description,
            depends_on: live.depends_on,
            dependents: live.dependents,
            tag: entry.tag.clone(),
            plain_english_role: entry.plain_english_role.clone(),
            impact_if_disabled: entry.impact_if_disabled.clone(),
            when_to_keep: entry.when_to_keep.clone(),
            safety: entry.safety_level,
            locked: entry.locked,
            in_catalog: true,
            presets: entry.presets,
        };
    }

    // Layer 2 heuristics for services not in services.toml.
    let is_ms = publisher == "Microsoft Windows";
    let tag = if is_ms { "Windows".to_string() } else { "Third-party".to_string() };
    let safety = if is_ms {
        SafetyLevel::Caution
    } else {
        SafetyLevel::Conditional
    };
    let plain_english_role = if !live.native_description.trim().is_empty() {
        live.native_description.clone()
    } else if is_ms {
        "Built-in Windows service (not in the curated catalog).".into()
    } else {
        format!("Third-party background service installed by {publisher}.")
    };
    let impact_if_disabled = if is_ms {
        "Unlisted Windows component — disabling may affect features that depend on it. Check dependencies before changing.".into()
    } else {
        format!("Background features, updaters, or hardware controls from {publisher} may stop working until re-enabled.")
    };
    let when_to_keep = if is_ms {
        "Keep at its current startup type unless you know which Windows feature owns it.".into()
    } else {
        format!("Keep if you actively use {publisher} software or hardware.")
    };

    ServiceInfo {
        template_name: if is_per_user_live {
            template.to_string()
        } else {
            live.name.clone()
        },
        name: live.name,
        is_per_user: is_per_user_live,
        display_name: live.display_name,
        status: live.status,
        start_type: live.start_type,
        pid: live.pid,
        ram_bytes: live.ram_bytes,
        binary_path: live.binary_path,
        svchost_group,
        publisher,
        native_description: live.native_description,
        depends_on: live.depends_on,
        dependents: live.dependents,
        tag,
        plain_english_role,
        impact_if_disabled,
        when_to_keep,
        safety,
        locked: false,
        in_catalog: false,
        presets: ServicePresets::default(),
    }
}

/// Enforce core safety policy before any change is applied.
pub fn can_edit(svc: &ServiceInfo, expert_mode: bool) -> Result<(), String> {
    if svc.locked {
        return Err(format!(
            "{} is hard-locked to protect Windows boot, security, and updates.",
            svc.name
        ));
    }
    if svc.safety == SafetyLevel::Critical && !expert_mode {
        return Err(format!(
            "{} is marked Critical — enable Expert Mode to modify it.",
            svc.name
        ));
    }
    Ok(())
}

/// Enumerate every Windows service, merging live data, heuristics, and `services.toml`.
pub fn list_services() -> Result<Vec<ServiceInfo>, String> {
    let catalog = ServiceCatalog::load();
    if !cfg!(windows) {
        return Ok(Vec::new());
    }
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
$ramByPid = @{}
foreach ($p in (Get-Process)) {
    $ramByPid[$p.Id] = [int64]$p.WorkingSet64
}
$delayed = @{}
Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Services\*' -Name DelayedAutostart -ErrorAction SilentlyContinue | ForEach-Object {
    if ($_.DelayedAutostart -eq 1) {
        $delayed[$_.PSChildName.ToLowerInvariant()] = $true
    }
}
$deps = @{}
$depBy = @{}
foreach ($gs in (Get-Service)) {
    $k = $gs.Name.ToLowerInvariant()
    $deps[$k] = @($gs.ServicesDependedOn | ForEach-Object { $_.Name })
    $depBy[$k] = @($gs.DependentServices | ForEach-Object { $_.Name })
}
$rows = foreach ($s in (Get-CimInstance -ClassName Win32_Service)) {
    $k = $s.Name.ToLowerInvariant()
    $pidVal = [uint32]$s.ProcessId
    $ram = if ($pidVal -gt 0 -and $ramByPid.ContainsKey([int]$pidVal)) { $ramByPid[[int]$pidVal] } else { 0 }
    [pscustomobject]@{
        Name = [string]$s.Name
        DisplayName = [string]$s.DisplayName
        State = [string]$s.State
        StartMode = [string]$s.StartMode
        Delayed = [bool]($delayed.ContainsKey($k))
        Pid = $pidVal
        Ram = [int64]$ram
        PathName = [string]$s.PathName
        Description = [string]$s.Description
        DependsOn = if ($deps.ContainsKey($k)) { $deps[$k] } else { @() }
        Dependents = if ($depBy.ContainsKey($k)) { $depBy[$k] } else { @() }
    }
}
$rows | ConvertTo-Json -Depth 4 -Compress
"#;
    let out = sys::powershell(script)?;
    let mut services: Vec<ServiceInfo> = sys::json_list(&out)
        .into_iter()
        .filter_map(|v| {
            let name = v["Name"].as_str()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let display_name = v["DisplayName"].as_str().unwrap_or(&name).trim().to_string();
            let status = ServiceStatus::from_live(v["State"].as_str().unwrap_or(""));
            let delayed = v["Delayed"].as_bool().unwrap_or(false);
            let start_type = StartType::from_live(v["StartMode"].as_str().unwrap_or(""), delayed);
            let pid = v["Pid"].as_u64().unwrap_or(0) as u32;
            let ram_bytes = v["Ram"].as_u64().unwrap_or(0);
            let binary_path = v["PathName"].as_str().unwrap_or("").trim().to_string();
            let native_description = v["Description"].as_str().unwrap_or("").trim().to_string();
            let str_vec = |key: &str| -> Vec<String> {
                match &v[key] {
                    serde_json::Value::Array(arr) => arr
                        .iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect(),
                    serde_json::Value::String(s) if !s.is_empty() => vec![s.clone()],
                    _ => Vec::new(),
                }
            };
            let live = RawLiveService {
                name,
                display_name,
                status,
                start_type,
                pid,
                ram_bytes,
                binary_path,
                native_description,
                depends_on: str_vec("DependsOn"),
                dependents: str_vec("Dependents"),
            };
            Some(merge_service(live, &catalog))
        })
        .collect();

    services.sort_by(|a, b| {
        a.safety
            .cmp(&b.safety)
            .then_with(|| a.display_name.to_ascii_lowercase().cmp(&b.display_name.to_ascii_lowercase()))
    });
    Ok(services)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    pub service_name: String,
    pub template_name: String,
    pub display_name: String,
    pub start_type: StartType,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceBackup {
    pub created_at: String,
    pub version: String,
    pub entries: Vec<BackupEntry>,
}

#[derive(Debug, Clone)]
pub struct BackupSummary {
    pub path: PathBuf,
    pub file_name: String,
    pub created_at: String,
    pub service_count: usize,
}

/// Save a snapshot of all current service start types before applying any changes.
pub fn write_backup_to(dir: &Path, services: &[ServiceInfo]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create backup folder: {e}"))?;
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for s in services {
        if matches!(s.start_type, StartType::Unknown | StartType::KeepCurrent) {
            continue;
        }
        let key = s.template_name.to_ascii_lowercase();
        if seen.insert(key) {
            entries.push(BackupEntry {
                service_name: s.name.clone(),
                template_name: s.template_name.clone(),
                display_name: s.display_name.clone(),
                start_type: s.start_type,
            });
        }
    }
    let backup = ServiceBackup {
        created_at: sys::time_stamp(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        entries,
    };
    let file = dir.join(format!("services_backup_{}.json", sys::file_stamp()));
    let json = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
    std::fs::write(&file, json).map_err(|e| format!("could not write backup {}: {e}", file.display()))?;
    Ok(file)
}

pub fn list_backups() -> Vec<BackupSummary> {
    list_backups_in(&settings::service_backups_dir())
}

pub fn list_backups_in(dir: &Path) -> Vec<BackupSummary> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<ServiceBackup>(&raw) {
                out.push(BackupSummary {
                    path,
                    file_name,
                    created_at: parsed.created_at,
                    service_count: parsed.entries.len(),
                });
            }
        }
    }
    out.sort_by(|a, b| b.file_name.cmp(&a.file_name));
    out
}

pub fn load_backup(path: &Path) -> Result<ServiceBackup, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("could not read backup: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid backup format: {e}"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub service_name: String,
    pub target: StartType,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceProfile {
    pub name: String,
    pub created_at: String,
    pub entries: Vec<ProfileEntry>,
}

#[derive(Debug, Clone)]
pub struct ProfileSummary {
    pub path: PathBuf,
    pub name: String,
    pub created_at: String,
    pub count: usize,
}

fn sanitize_profile_filename(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let trimmed = clean.trim_matches('_');
    if trimmed.is_empty() {
        format!("profile_{}", sys::file_stamp())
    } else {
        trimmed.to_string()
    }
}

pub fn export_profile(name: &str, entries: Vec<ProfileEntry>) -> Result<PathBuf, String> {
    export_profile_to(&settings::profiles_dir(), name, entries)
}

pub fn export_profile_to(dir: &Path, name: &str, entries: Vec<ProfileEntry>) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create profiles folder: {e}"))?;
    let safe = sanitize_profile_filename(name);
    let profile = ServiceProfile {
        name: if name.trim().is_empty() { safe.clone() } else { name.trim().to_string() },
        created_at: sys::time_stamp(),
        entries,
    };
    let path = dir.join(format!("{safe}.json"));
    let json = serde_json::to_string_pretty(&profile).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("could not write profile: {e}"))?;
    Ok(path)
}

pub fn list_profiles() -> Vec<ProfileSummary> {
    list_profiles_in(&settings::profiles_dir())
}

pub fn list_profiles_in(dir: &Path) -> Vec<ProfileSummary> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(profile) = serde_json::from_str::<ServiceProfile>(&raw) {
                out.push(ProfileSummary {
                    path,
                    name: profile.name,
                    created_at: profile.created_at,
                    count: profile.entries.len(),
                });
            }
        }
    }
    out.sort_by_key(|a| a.name.to_ascii_lowercase());
    out
}

pub fn import_profile(path: &Path) -> Result<ServiceProfile, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("could not read profile: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid profile format: {e}"))
}

#[derive(Debug, Default, Clone)]
pub struct ApplyOutcome {
    pub backup_path: Option<PathBuf>,
    pub applied: usize,
    pub registry_fallbacks: usize,
    pub skipped: Vec<(String, String)>,
    pub errors: Vec<(String, String)>,
}

/// Set a single service's start type via `sc.exe config`, falling back to registry `Start`
/// and `DelayedAutostart` if `sc.exe` is refused. Returns `Ok(used_reg_fallback)`.
fn configure_service_start(template_name: &str, target: StartType) -> Result<bool, String> {
    let Some(sc_arg) = target.sc_arg() else {
        return Ok(false);
    };
    if !cfg!(windows) {
        return Err("only available on Windows".into());
    }
    let start_arg = format!("start= {sc_arg}");
    // `sc.exe` expects `start=` and `<mode>` as separate tokens.
    let sc_res = sys::run_tool("sc.exe", &["config", template_name, "start=", sc_arg]);
    if sc_res.is_ok() {
        return Ok(false);
    }
    let sc_err = sc_res.err().unwrap_or_default();
    let Some((start_val, delayed_val)) = target.reg_values() else {
        return Err(format!("sc config ({start_arg}) failed: {sc_err}"));
    };
    let key = format!("HKLM\\SYSTEM\\CurrentControlSet\\Services\\{template_name}");
    let start_s = start_val.to_string();
    let delayed_s = delayed_val.to_string();
    sys::run_tool("reg.exe", &["add", &key, "/v", "Start", "/t", "REG_DWORD", "/d", &start_s, "/f"])
        .map_err(|reg_err| format!("sc config failed ({sc_err}); registry fallback failed ({reg_err})"))?;
    let _ = sys::run_tool(
        "reg.exe",
        &["add", &key, "/v", "DelayedAutostart", "/t", "REG_DWORD", "/d", &delayed_s, "/f"],
    );
    Ok(true)
}

/// Apply queued start-type changes with a mandatory pre-apply snapshot backup.
pub fn apply_changes(
    all_services: &[ServiceInfo],
    changes: &[(ServiceInfo, StartType)],
    expert_mode: bool,
    progress: &Progress,
) -> Result<ApplyOutcome, String> {
    if changes.is_empty() {
        return Ok(ApplyOutcome::default());
    }
    let catalog = ServiceCatalog::load();
    progress.set_label("Saving snapshot backup of current service settings…");
    let backup_path = write_backup_to(&settings::service_backups_dir(), all_services)?;
    let mut outcome = ApplyOutcome {
        backup_path: Some(backup_path),
        ..Default::default()
    };

    progress.set_total(changes.len());
    for (svc, target) in changes {
        if progress.is_cancelled() {
            outcome.skipped.push((svc.display_name.clone(), "cancelled".into()));
            break;
        }
        // Defense-in-depth: re-check catalog lock flag regardless of caller input.
        if catalog.is_locked(&svc.name) || catalog.is_locked(&svc.template_name) {
            outcome.skipped.push((
                svc.display_name.clone(),
                "hard-locked Windows service".into(),
            ));
            progress.step();
            continue;
        }
        if let Err(reason) = can_edit(svc, expert_mode) {
            outcome.skipped.push((svc.display_name.clone(), reason));
            progress.step();
            continue;
        }
        if matches!(target, StartType::KeepCurrent | StartType::Unknown) || *target == svc.start_type {
            progress.step();
            continue;
        }
        progress.set_label(format!("Updating {} → {}…", svc.display_name, target.label()));
        match configure_service_start(&svc.template_name, *target) {
            Ok(used_fallback) => {
                outcome.applied += 1;
                if used_fallback {
                    outcome.registry_fallbacks += 1;
                }
                // Best-effort stop when disabling a currently running service.
                if *target == StartType::Disabled && svc.status == ServiceStatus::Running {
                    let _ = sys::run_tool("sc.exe", &["stop", &svc.name]);
                }
            }
            Err(e) => outcome.errors.push((svc.display_name.clone(), e)),
        }
        progress.step();
    }
    Ok(outcome)
}

/// Restore service start types from a previously saved snapshot backup.
pub fn restore_backup(
    backup_path: &Path,
    live_services: &[ServiceInfo],
    progress: &Progress,
) -> Result<ApplyOutcome, String> {
    let backup = load_backup(backup_path)?;
    let catalog = ServiceCatalog::load();
    let live_by_template: HashMap<String, &ServiceInfo> = live_services
        .iter()
        .map(|s| (s.template_name.to_ascii_lowercase(), s))
        .collect();

    let mut to_restore: Vec<(ServiceInfo, StartType)> = Vec::new();
    for entry in backup.entries {
        if catalog.is_locked(&entry.service_name) || catalog.is_locked(&entry.template_name) {
            continue;
        }
        if let Some(live) = live_by_template.get(&entry.template_name.to_ascii_lowercase()) {
            if live.start_type != entry.start_type
                && !matches!(entry.start_type, StartType::KeepCurrent | StartType::Unknown)
            {
                to_restore.push(((*live).clone(), entry.start_type));
            }
        }
    }

    if to_restore.is_empty() {
        return Ok(ApplyOutcome::default());
    }

    let mut outcome = ApplyOutcome::default();
    progress.set_total(to_restore.len());
    for (svc, target) in &to_restore {
        if progress.is_cancelled() {
            break;
        }
        progress.set_label(format!("Restoring {} → {}…", svc.display_name, target.label()));
        match configure_service_start(&svc.template_name, *target) {
            Ok(used_fallback) => {
                outcome.applied += 1;
                if used_fallback {
                    outcome.registry_fallbacks += 1;
                }
            }
            Err(e) => outcome.errors.push((svc.display_name.clone(), e)),
        }
        progress.step();
    }
    Ok(outcome)
}

/// Start a service right now via `sc.exe start`.
pub fn start_service_now(service_name: &str) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("only available on Windows".into());
    }
    sys::run_tool("sc.exe", &["start", service_name]).map(|_| ())
}

/// Stop a service right now via `sc.exe stop` (refuses hard-locked services).
pub fn stop_service_now(service_name: &str) -> Result<(), String> {
    let catalog = ServiceCatalog::load();
    if catalog.is_locked(service_name) {
        return Err(format!(
            "{service_name} is hard-locked to protect Windows boot, security, and updates."
        ));
    }
    if !cfg!(windows) {
        return Err("only available on Windows".into());
    }
    sys::run_tool("sc.exe", &["stop", service_name]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_LOCKED: &[&str] = &[
        // Update (6)
        "wuauserv", "DoSvc", "BITS", "UsoSvc", "WaaSMedicSvc", "TrustedInstaller",
        // Core (19)
        "RpcSs", "DcomLaunch", "RpcEptMapper", "LSM", "SamSs", "PlugPlay", "Power",
        "ProfSvc", "EventLog", "CryptSvc", "KeyIso", "Schedule", "SystemEventsBroker",
        "UserManager", "BrokerInfrastructure", "CoreMessagingRegistrar", "gpsvc",
        "Winmgmt", "Appinfo",
        // Security (13)
        "BFE", "mpssvc", "WinDefend", "WdNisSvc", "SecurityHealthService", "wscsvc",
        "MDCoreSvc", "SgrmBroker", "webthreatdefsvc", "webthreatdefusersvc", "BDESVC",
        "NgcSvc", "NgcCtnrSvc",
    ];

    #[test]
    fn catalog_is_valid_unique_and_respects_locks() {
        let cat = ServiceCatalog::load();
        assert!(cat.entries().len() >= 170, "expected >= 170 services, got {}", cat.entries().len());

        let mut seen = HashSet::new();
        let mut locked_count = 0usize;
        for entry in cat.entries() {
            let key = entry.service_name.to_ascii_lowercase();
            assert!(seen.insert(key), "duplicate service in services.toml: {}", entry.service_name);
            assert!(!entry.plain_english_role.trim().is_empty(), "empty role for {}", entry.service_name);
            assert!(!entry.impact_if_disabled.trim().is_empty(), "empty impact for {}", entry.service_name);
            assert!(!entry.when_to_keep.trim().is_empty(), "empty when_to_keep for {}", entry.service_name);
            if entry.locked {
                locked_count += 1;
                assert_eq!(entry.presets.recommended, StartType::KeepCurrent, "{} locked must stay KeepCurrent", entry.service_name);
                assert_eq!(entry.presets.extreme, StartType::KeepCurrent, "{} locked must stay KeepCurrent", entry.service_name);
                assert_eq!(entry.presets.barebones, StartType::KeepCurrent, "{} locked must stay KeepCurrent", entry.service_name);
            }
        }
        assert_eq!(locked_count, EXPECTED_LOCKED.len(), "locked count must match expected 38 services");
        for name in EXPECTED_LOCKED {
            assert!(cat.is_locked(name), "expected {name} to be hard-locked");
        }
        // Per-user instance of a locked template inherits lock.
        assert!(cat.is_locked("webthreatdefusersvc_4a2f1"));
    }

    #[test]
    fn per_user_suffix_detection() {
        assert_eq!(strip_per_user_suffix("CDPUserSvc_4a2f1"), ("CDPUserSvc", true));
        assert_eq!(strip_per_user_suffix("WpnUserService_108bc2a"), ("WpnUserService", true));
        assert_eq!(strip_per_user_suffix("DiagTrack"), ("DiagTrack", false));
        assert_eq!(strip_per_user_suffix("My_Service"), ("My_Service", false));
        assert_eq!(strip_per_user_suffix("Short_ab"), ("Short_ab", false));
    }

    #[test]
    fn heuristics_and_merge() {
        let cat = ServiceCatalog::load();
        assert_eq!(
            extract_svchost_group(r"C:\WINDOWS\system32\svchost.exe -k netsvcs -p").as_deref(),
            Some("netsvcs")
        );
        assert_eq!(extract_svchost_group(r"C:\Program Files\App\svc.exe"), None);
        assert_eq!(infer_publisher(r"C:\WINDOWS\system32\svchost.exe -k LocalService"), "Microsoft Windows");
        assert_eq!(infer_publisher(r#""C:\Program Files\NVIDIA Corporation\Display\nvdisplay.exe""#), "NVIDIA Corporation");

        let live = RawLiveService {
            name: "CDPUserSvc_9f01a".into(),
            display_name: "Connected Devices Platform User Service_9f01a".into(),
            status: ServiceStatus::Running,
            start_type: StartType::Automatic,
            pid: 4120,
            ram_bytes: 18 << 20,
            binary_path: r"C:\WINDOWS\system32\svchost.exe -k UnistackSvcGroup".into(),
            native_description: "Per-user CDP".into(),
            depends_on: vec!["CDPSvc".into()],
            dependents: Vec::new(),
        };
        let merged = merge_service(live, &cat);
        assert!(merged.in_catalog);
        assert!(merged.is_per_user);
        assert_eq!(merged.template_name, "CDPUserSvc");
        assert_eq!(merged.svchost_group.as_deref(), Some("UnistackSvcGroup"));
        assert!(!merged.locked);
        assert_eq!(merged.preset_target(ServicePreset::Recommended), Some(StartType::Manual));
    }

    #[test]
    fn safety_gates_enforce_locks_and_expert_mode() {
        let cat = ServiceCatalog::load();
        let mk = |name: &str| {
            merge_service(
                RawLiveService {
                    name: name.into(),
                    display_name: name.into(),
                    status: ServiceStatus::Running,
                    start_type: StartType::Automatic,
                    pid: 100,
                    ram_bytes: 0,
                    binary_path: r"C:\Windows\System32\svchost.exe".into(),
                    native_description: String::new(),
                    depends_on: Vec::new(),
                    dependents: Vec::new(),
                },
                &cat,
            )
        };
        let defender = mk("WinDefend");
        assert!(can_edit(&defender, false).is_err());
        assert!(can_edit(&defender, true).is_err());
        assert!(stop_service_now("WinDefend").is_err());

        let vault = mk("VaultSvc");
        assert_eq!(vault.safety, SafetyLevel::Critical);
        assert!(!vault.locked);
        assert!(can_edit(&vault, false).is_err());
        assert!(can_edit(&vault, true).is_ok());

        let telemetry = mk("DiagTrack");
        assert!(can_edit(&telemetry, false).is_ok());
    }

    #[test]
    fn backup_and_profile_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("scx-svc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let cat = ServiceCatalog::load();
        let svc = merge_service(
            RawLiveService {
                name: "DiagTrack".into(),
                display_name: "Telemetry".into(),
                status: ServiceStatus::Running,
                start_type: StartType::Automatic,
                pid: 42,
                ram_bytes: 1024,
                binary_path: r"C:\Windows\System32\svchost.exe -k utcsvc".into(),
                native_description: String::new(),
                depends_on: Vec::new(),
                dependents: Vec::new(),
            },
            &cat,
        );
        let backup_file = write_backup_to(&tmp.join("backups"), &[svc]).unwrap();
        let backups = list_backups_in(&tmp.join("backups"));
        assert_eq!(backups.len(), 1);
        let loaded = load_backup(&backup_file).unwrap();
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].service_name, "DiagTrack");
        assert_eq!(loaded.entries[0].start_type, StartType::Automatic);

        let prof_file = export_profile_to(
            &tmp.join("profiles"),
            "Gaming Minimal",
            vec![ProfileEntry {
                service_name: "DiagTrack".into(),
                target: StartType::Disabled,
            }],
        )
        .unwrap();
        let profiles = list_profiles_in(&tmp.join("profiles"));
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Gaming Minimal");
        let imported = import_profile(&prof_file).unwrap();
        assert_eq!(imported.entries.len(), 1);
        assert_eq!(imported.entries[0].target, StartType::Disabled);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
