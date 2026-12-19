//! Windows settings debloat catalog (`debloat.toml`), live state probing,
//! dry-run command previews, snapshot backups, and reversible tweak execution.

use crate::progress::Progress;
use crate::settings;
use crate::sys;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const BUILTIN_DEBLOAT_TOML: &str = include_str!("debloat.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RiskLevel {
    Safe,
    Moderate,
    Aggressive,
    Critical,
}

impl RiskLevel {
    pub fn label(self) -> &'static str {
        match self {
            RiskLevel::Safe => "Safe",
            RiskLevel::Moderate => "Moderate",
            RiskLevel::Aggressive => "Aggressive",
            RiskLevel::Critical => "Critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebloatPreset {
    Recommended,
    Extreme,
    Barebones,
}

impl DebloatPreset {
    pub fn label(self) -> &'static str {
        match self {
            DebloatPreset::Recommended => "Recommended",
            DebloatPreset::Extreme => "Extreme",
            DebloatPreset::Barebones => "Barebones",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetFlags {
    #[serde(default)]
    pub recommended: bool,
    #[serde(default)]
    pub extreme: bool,
    #[serde(default)]
    pub barebones: bool,
}

impl PresetFlags {
    pub fn includes(self, preset: DebloatPreset) -> bool {
        match preset {
            DebloatPreset::Recommended => self.recommended,
            DebloatPreset::Extreme => self.extreme,
            DebloatPreset::Barebones => self.barebones,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppRule {
    pub id: String,
    pub name: String,
    pub package_pattern: String,
    pub category: String,
    pub description: String,
    pub risk_level: RiskLevel,
    pub reinstallable_via_store: bool,
    pub presets: PresetFlags,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum TweakAction {
    RegSet {
        reg: String,
        name: String,
        #[serde(rename = "type")]
        value_type: String,
        value: String,
    },
    RegDelete {
        reg: String,
        name: String,
        #[allow(dead_code)]
        delete: bool,
    },
    RegDeleteKey {
        reg: String,
        #[allow(dead_code)]
        delete_key: bool,
    },
    Task {
        task: String,
        state: String,
    },
    Ps {
        ps: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct TweakEntry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub impact: String,
    pub risk_level: RiskLevel,
    pub presets: PresetFlags,
    #[serde(default)]
    pub min_build: Option<u32>,
    #[serde(default)]
    pub check: Option<String>,
    pub apply: Vec<TweakAction>,
    pub revert: Vec<TweakAction>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DebloatCatalog {
    pub protected: Vec<String>,
    #[serde(rename = "app")]
    pub apps: Vec<AppRule>,
    #[serde(rename = "tweak")]
    pub tweaks: Vec<TweakEntry>,
}

impl DebloatCatalog {
    pub fn load() -> Self {
        toml::from_str(BUILTIN_DEBLOAT_TOML).expect("built-in debloat.toml must be valid TOML")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TweakState {
    Active,
    Inactive,
    Unsupported,
    Unknown,
}

impl TweakState {
    pub fn label(self) -> &'static str {
        match self {
            TweakState::Active => "Active",
            TweakState::Inactive => "Inactive",
            TweakState::Unsupported => "Win 11 only",
            TweakState::Unknown => "Unknown",
        }
    }
}

/// Detect the current Windows OS build number (e.g. 19045 on Win 10, 22631 / 26100 on Win 11).
pub fn windows_build() -> Option<u32> {
    if !cfg!(windows) {
        return None;
    }
    #[cfg(windows)]
    {
        use crate::reg::{self, Hive};
        let key = reg::open(Hive::Hklm, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")?;
        reg::string(&key, "CurrentBuildNumber")?.parse::<u32>().ok()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Probe live state (Active / Inactive / Unsupported) for every tweak in a single batched PowerShell call.
pub fn probe_all(catalog: &DebloatCatalog) -> HashMap<String, TweakState> {
    let mut out = HashMap::with_capacity(catalog.tweaks.len());
    if !cfg!(windows) {
        for t in &catalog.tweaks {
            out.insert(t.id.clone(), TweakState::Unknown);
        }
        return out;
    }

    let build = windows_build();
    let mut script = String::from("$ErrorActionPreference='SilentlyContinue'; $r = @{}\n");
    for t in &catalog.tweaks {
        if let (Some(min_b), Some(cur_b)) = (t.min_build, build) {
            if cur_b < min_b {
                out.insert(t.id.clone(), TweakState::Unsupported);
                continue;
            }
        }
        if let Some(expr) = &t.check {
            script.push_str(&format!(
                "$r[{}] = try {{ [bool]({expr}) }} catch {{ $false }}\n",
                sys::ps_quote(&t.id)
            ));
        } else {
            out.insert(t.id.clone(), TweakState::Unknown);
        }
    }
    script.push_str("$r | ConvertTo-Json -Compress");

    if let Ok(raw) = sys::powershell(&script) {
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw.trim()) {
            for t in &catalog.tweaks {
                if out.contains_key(&t.id) {
                    continue;
                }
                let state = match map.get(&t.id).and_then(|v| v.as_bool()) {
                    Some(true) => TweakState::Active,
                    Some(false) => TweakState::Inactive,
                    None => TweakState::Unknown,
                };
                out.insert(t.id.clone(), state);
            }
        }
    }
    for t in &catalog.tweaks {
        out.entry(t.id.clone()).or_insert(TweakState::Unknown);
    }
    out
}

fn reg_type_flag(value_type: &str) -> &'static str {
    match value_type.to_ascii_lowercase().as_str() {
        "dword" | "reg_dword" => "REG_DWORD",
        "qword" | "reg_qword" => "REG_QWORD",
        "expand" | "reg_expand_sz" => "REG_EXPAND_SZ",
        _ => "REG_SZ",
    }
}

/// Human-readable command string matching the exact command executed for `action`.
pub fn format_action(action: &TweakAction) -> String {
    match action {
        TweakAction::RegSet {
            reg,
            name,
            value_type,
            value,
        } => {
            let rt = reg_type_flag(value_type);
            if name.is_empty() {
                format!("reg.exe add \"{reg}\" /ve /t {rt} /d \"{value}\" /f")
            } else {
                format!("reg.exe add \"{reg}\" /v \"{name}\" /t {rt} /d \"{value}\" /f")
            }
        }
        TweakAction::RegDelete { reg, name, .. } => {
            if name.is_empty() {
                format!("reg.exe delete \"{reg}\" /ve /f")
            } else {
                format!("reg.exe delete \"{reg}\" /v \"{name}\" /f")
            }
        }
        TweakAction::RegDeleteKey { reg, .. } => {
            format!("reg.exe delete \"{reg}\" /f")
        }
        TweakAction::Task { task, state } => {
            let flag = if state.eq_ignore_ascii_case("disable") {
                "/DISABLE"
            } else {
                "/ENABLE"
            };
            format!("schtasks.exe /Change /TN \"{task}\" {flag}")
        }
        TweakAction::Ps { ps } => format!("powershell: {ps}"),
    }
}

/// Dry-run preview of the exact commands that will run for a tweak.
pub fn preview_commands(tweak: &TweakEntry, revert: bool) -> Vec<String> {
    let actions = if revert { &tweak.revert } else { &tweak.apply };
    actions.iter().map(format_action).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedRegValue {
    pub reg: String,
    pub name: String,
    pub existed: bool,
    pub value_type: Option<String>,
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakBackup {
    pub tweak_id: String,
    pub created_at: String,
    pub values: Vec<SavedRegValue>,
}

fn reg_to_ps_path(reg: &str) -> String {
    if let Some(rest) = reg.strip_prefix("HKCU\\") {
        format!("HKCU:\\{rest}")
    } else if let Some(rest) = reg.strip_prefix("HKLM\\") {
        format!("HKLM:\\{rest}")
    } else {
        reg.to_string()
    }
}

/// Snapshot the previous registry values touched by a tweak before applying it.
pub fn save_tweak_backup_in(dir: &Path, tweak: &TweakEntry, values: Vec<SavedRegValue>) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create tweak backup folder: {e}"))?;
    let backup = TweakBackup {
        tweak_id: tweak.id.clone(),
        created_at: sys::time_stamp(),
        values,
    };
    let file = dir.join(format!("tweak_{}_{}.json", tweak.id, sys::file_stamp()));
    let json = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
    std::fs::write(&file, json).map_err(|e| e.to_string())?;
    Ok(file)
}

pub fn load_latest_tweak_backup_in(dir: &Path, tweak_id: &str) -> Option<TweakBackup> {
    let prefix = format!("tweak_{tweak_id}_");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("json")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    files.sort();
    let newest = files.pop()?;
    let raw = std::fs::read_to_string(newest).ok()?;
    serde_json::from_str(&raw).ok()
}

fn snapshot_tweak_registry(tweak: &TweakEntry) -> Vec<SavedRegValue> {
    let mut targets: Vec<(String, String)> = Vec::new();
    let mut seen = HashSet::new();
    for action in &tweak.apply {
        match action {
            TweakAction::RegSet { reg, name, .. } | TweakAction::RegDelete { reg, name, .. } => {
                let k = format!("{}|{}", reg.to_ascii_lowercase(), name.to_ascii_lowercase());
                if seen.insert(k) {
                    targets.push((reg.clone(), name.clone()));
                }
            }
            _ => {}
        }
    }
    if targets.is_empty() || !cfg!(windows) {
        return Vec::new();
    }

    let mut script = String::from("$ErrorActionPreference='SilentlyContinue'; $items = @()\n");
    for (reg, name) in &targets {
        let ps_path = reg_to_ps_path(reg);
        let prop_name = if name.is_empty() { "(default)" } else { name.as_str() };
        script.push_str(&format!(
            "$p = {}; $n = {}; $ex = $false; $vt = $null; $val = $null; \
             if (Test-Path $p) {{ $k = Get-Item $p; if ($null -ne $k) {{ \
                 $raw = $k.GetValue({}, $null, 'DoNotExpandEnvironmentNames'); \
                 if ($null -ne $raw) {{ \
                     $ex = $true; \
                     $kind = [string]$k.GetValueKind({}); \
                     $vt = if ($kind -eq 'DWord') {{ 'dword' }} elseif ($kind -eq 'QWord') {{ 'qword' }} else {{ 'string' }}; \
                     $val = [string]$raw; \
                 }} \
             }} }}; \
             $items += [pscustomobject]@{{ reg = {}; name = {}; existed = $ex; value_type = $vt; value = $val }}\n",
            sys::ps_quote(&ps_path),
            sys::ps_quote(prop_name),
            sys::ps_quote(name),
            sys::ps_quote(name),
            sys::ps_quote(reg),
            sys::ps_quote(name),
        ));
    }
    script.push_str("$items | ConvertTo-Json -Compress");

    match sys::powershell(&script) {
        Ok(out) => sys::json_list(&out)
            .into_iter()
            .filter_map(|v| serde_json::from_value::<SavedRegValue>(v).ok())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn run_action(action: &TweakAction) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("only available on Windows".into());
    }
    match action {
        TweakAction::RegSet {
            reg,
            name,
            value_type,
            value,
        } => {
            let rt = reg_type_flag(value_type);
            if name.is_empty() {
                sys::run_tool("reg.exe", &["add", reg, "/ve", "/t", rt, "/d", value, "/f"]).map(|_| ())
            } else {
                sys::run_tool("reg.exe", &["add", reg, "/v", name, "/t", rt, "/d", value, "/f"]).map(|_| ())
            }
        }
        TweakAction::RegDelete { reg, name, .. } => {
            let res = if name.is_empty() {
                sys::run_tool("reg.exe", &["delete", reg, "/ve", "/f"])
            } else {
                sys::run_tool("reg.exe", &["delete", reg, "/v", name, "/f"])
            };
            // Deleting an already-absent value is fine.
            match res {
                Ok(_) => Ok(()),
                Err(e) if e.to_ascii_lowercase().contains("unable to find") => Ok(()),
                Err(e) => Err(e),
            }
        }
        TweakAction::RegDeleteKey { reg, .. } => match sys::run_tool("reg.exe", &["delete", reg, "/f"]) {
            Ok(_) => Ok(()),
            Err(e) if e.to_ascii_lowercase().contains("unable to find") => Ok(()),
            Err(e) => Err(e),
        },
        TweakAction::Task { task, state } => {
            let flag = if state.eq_ignore_ascii_case("disable") {
                "/DISABLE"
            } else {
                "/ENABLE"
            };
            match sys::run_tool("schtasks.exe", &["/Change", "/TN", task, flag]) {
                Ok(_) => Ok(()),
                Err(e)
                    if e.to_ascii_lowercase().contains("cannot find")
                        || e.to_ascii_lowercase().contains("does not exist") =>
                {
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        TweakAction::Ps { ps } => sys::powershell(ps).map(|_| ()),
    }
}

#[derive(Debug, Default, Clone)]
pub struct TweakRunOutcome {
    pub succeeded: usize,
    pub errors: Vec<(String, String)>,
}

/// Execute (apply or revert) a list of tweaks, saving backups before apply and restoring
/// saved backups first on revert, while streaming every log line to `log`.
pub fn execute_tweaks(
    tweaks: &[TweakEntry],
    revert: bool,
    progress: &Progress,
    mut log: impl FnMut(String),
) -> TweakRunOutcome {
    let mut outcome = TweakRunOutcome::default();
    let backup_dir = settings::tweak_backups_dir();
    let build = windows_build();

    for tweak in tweaks {
        if progress.is_cancelled() {
            log(format!("Stopped before '{}'.", tweak.name));
            break;
        }
        if let (Some(min_b), Some(cur_b)) = (tweak.min_build, build) {
            if cur_b < min_b {
                log(format!("Skipped '{}' (requires Windows 11 build {min_b}+).", tweak.name));
                progress.step();
                continue;
            }
        }

        let verb = if revert { "Reverting" } else { "Applying" };
        progress.set_label(format!("{verb} {}…", tweak.name));
        log(format!("=== {verb}: {} ===", tweak.name));

        let mut tweak_ok = true;
        if !revert {
            let saved = snapshot_tweak_registry(tweak);
            if !saved.is_empty() {
                match save_tweak_backup_in(&backup_dir, tweak, saved) {
                    Ok(path) => log(format!(
                        "  [backup] saved previous values -> {}",
                        path.file_name().and_then(|n| n.to_str()).unwrap_or("")
                    )),
                    Err(e) => log(format!("  [warn] could not write backup: {e}")),
                }
            }
            for action in &tweak.apply {
                log(format!("  > {}", format_action(action)));
                if let Err(e) = run_action(action) {
                    log(format!("  [error] {e}"));
                    outcome.errors.push((tweak.name.clone(), e));
                    tweak_ok = false;
                }
            }
        } else {
            // Revert: restore saved pre-apply registry values first when a backup exists,
            // then run any remaining non-registry or fallback actions from `tweak.revert`.
            let mut restored_keys: HashSet<String> = HashSet::new();
            if let Some(backup) = load_latest_tweak_backup_in(&backup_dir, &tweak.id) {
                log(format!("  [restore] using saved snapshot from {}", backup.created_at));
                for val in &backup.values {
                    let action = if val.existed {
                        TweakAction::RegSet {
                            reg: val.reg.clone(),
                            name: val.name.clone(),
                            value_type: val.value_type.clone().unwrap_or_else(|| "dword".into()),
                            value: val.value.clone().unwrap_or_default(),
                        }
                    } else {
                        TweakAction::RegDelete {
                            reg: val.reg.clone(),
                            name: val.name.clone(),
                            delete: true,
                        }
                    };
                    log(format!("  > {}", format_action(&action)));
                    if let Err(e) = run_action(&action) {
                        log(format!("  [error] {e}"));
                        outcome.errors.push((tweak.name.clone(), e));
                        tweak_ok = false;
                    } else {
                        restored_keys.insert(format!(
                            "{}|{}",
                            val.reg.to_ascii_lowercase(),
                            val.name.to_ascii_lowercase()
                        ));
                    }
                }
            }
            for action in &tweak.revert {
                let already_restored = match action {
                    TweakAction::RegSet { reg, name, .. } | TweakAction::RegDelete { reg, name, .. } => {
                        restored_keys.contains(&format!(
                            "{}|{}",
                            reg.to_ascii_lowercase(),
                            name.to_ascii_lowercase()
                        ))
                    }
                    _ => false,
                };
                if already_restored {
                    continue;
                }
                log(format!("  > {}", format_action(action)));
                if let Err(e) = run_action(action) {
                    log(format!("  [error] {e}"));
                    outcome.errors.push((tweak.name.clone(), e));
                    tweak_ok = false;
                }
            }
        }

        if tweak_ok {
            outcome.succeeded += 1;
            log(format!("  [ok] {}", tweak.name));
        }
        progress.step();
    }

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debloat_catalog_is_valid_and_safe() {
        let cat = DebloatCatalog::load();
        assert!(cat.apps.len() >= 103, "expected >= 103 apps, got {}", cat.apps.len());
        assert!(cat.protected.len() >= 34, "expected >= 34 protected patterns, got {}", cat.protected.len());
        assert_eq!(cat.tweaks.len(), 30, "expected exactly 30 tweaks");

        let mut app_ids = HashSet::new();
        for a in &cat.apps {
            assert!(app_ids.insert(a.id.clone()), "duplicate app id: {}", a.id);
            assert!(!a.name.trim().is_empty());
            assert!(!a.package_pattern.trim().is_empty());
            // Popular user-installed apps must never be auto-selected in any preset.
            if matches!(a.id.as_str(), "spotify" | "whatsapp" | "dolby" | "minecraft" | "roblox") {
                assert!(!a.presets.recommended && !a.presets.extreme && !a.presets.barebones, "{} must not be auto-selected", a.id);
            }
        }

        let mut tweak_ids = HashSet::new();
        for t in &cat.tweaks {
            assert!(tweak_ids.insert(t.id.clone()), "duplicate tweak id: {}", t.id);
            assert!(!t.apply.is_empty(), "empty apply for {}", t.id);
            assert!(!t.revert.is_empty(), "empty revert for {}", t.id);

            // Safety invariants from the spec:
            for act in t.apply.iter().chain(t.revert.iter()) {
                match act {
                    TweakAction::RegSet { reg, name, value, .. } => {
                        if name.eq_ignore_ascii_case("DODownloadMode") {
                            assert_ne!(value, "100", "DODownloadMode must never be 100");
                        }
                        assert!(!name.eq_ignore_ascii_case("ShowSuperHidden"), "must never touch ShowSuperHidden");
                        if reg.to_ascii_lowercase().contains("\\policies\\") {
                            assert!(
                                t.impact.to_ascii_lowercase().contains("managed by your organization"),
                                "policy tweak {} must note 'managed by your organization' in impact",
                                t.id
                            );
                        }
                    }
                    TweakAction::Ps { ps } if t.id == "onedrive-uninstall" => {
                        assert!(!ps.to_ascii_lowercase().contains("remove-item"), "OneDrive uninstall must never delete user files");
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn preview_commands_handles_default_reg_and_tasks() {
        let cat = DebloatCatalog::load();
        let ctx_menu = cat.tweaks.iter().find(|t| t.id == "classic-context-menu").unwrap();
        let cmds = preview_commands(ctx_menu, false);
        assert!(cmds[0].contains("/ve"), "empty reg name must emit /ve: {}", cmds[0]);
        let rev = preview_commands(ctx_menu, true);
        assert!(rev[0].starts_with("reg.exe delete "));

        let compat = cat.tweaks.iter().find(|t| t.id == "compat-telemetry-tasks-off").unwrap();
        let cmds = preview_commands(compat, false);
        assert!(cmds.iter().all(|c| c.contains("schtasks.exe /Change") && c.ends_with("/DISABLE")));
        let rev = preview_commands(compat, true);
        assert!(rev.iter().all(|c| c.contains("schtasks.exe /Change") && c.ends_with("/ENABLE")));
    }

    #[test]
    fn tweak_backup_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("scx-tweak-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let cat = DebloatCatalog::load();
        let tweak = &cat.tweaks[0];
        let saved = vec![SavedRegValue {
            reg: r"HKCU\Software\Test".into(),
            name: "Flag".into(),
            existed: true,
            value_type: Some("dword".into()),
            value: Some("1".into()),
        }];
        save_tweak_backup_in(&tmp, tweak, saved).unwrap();
        let loaded = load_latest_tweak_backup_in(&tmp, &tweak.id).expect("backup should load");
        assert_eq!(loaded.tweak_id, tweak.id);
        assert_eq!(loaded.values.len(), 1);
        assert!(loaded.values[0].existed);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
