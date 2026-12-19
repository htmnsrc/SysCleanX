//! Preinstalled Microsoft Store (AppX) bloat removal backed by `debloat.toml`.
//!
//! Explicit `[[app]]` rules in `debloat.toml` win over `protected` wildcards (for example,
//! Widgets `MicrosoftWindows.Client.WebExperience` is removable even though
//! `MicrosoftWindows.Client.*` is protected). Core frameworks, shell hosts, security UI,
//! `winget`, `StorePurchaseApp` and codecs stay permanently protected.
//!
//! Apps marked `risk_level = "Critical"` (Store, Photos, Notepad, Terminal, Paint,
//! Snipping Tool, Calculator) are locked unless the user explicitly enables
//! "Unlock Critical Removals".

use crate::tweaks::{DebloatCatalog, PresetFlags, RiskLevel};
use crate::util::wildcard_match;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Bloat,
    Optional,
    Other,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::Bloat => "Recommended to remove",
            Category::Optional => "Optional",
            Category::Other => "Other apps",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppxPackage {
    pub name: String,
    pub full_name: String,
    pub version: String,
    pub category: Category,
    pub protected: bool,
    pub friendly: String,
    pub app_category: String,
    pub description: String,
    pub risk: RiskLevel,
    pub reinstallable: bool,
    pub presets: PresetFlags,
    pub in_catalog: bool,
}

impl AppxPackage {
    /// Whether this package is allowed to be removed under the current critical-unlock setting.
    pub fn removable(&self, unlock_critical: bool) -> bool {
        !self.protected && (self.risk != RiskLevel::Critical || unlock_critical)
    }
}

fn catalog() -> &'static DebloatCatalog {
    static CATALOG: OnceLock<DebloatCatalog> = OnceLock::new();
    CATALOG.get_or_init(DebloatCatalog::load)
}

#[derive(Debug, Clone)]
pub struct Classification {
    pub category: Category,
    pub protected: bool,
    pub friendly: String,
    pub app_category: String,
    pub description: String,
    pub risk: RiskLevel,
    pub reinstallable: bool,
    pub presets: PresetFlags,
    pub in_catalog: bool,
}

/// Detailed classification against `debloat.toml`.
pub fn classify_detailed(name: &str, system_signed: bool) -> Classification {
    let cat = catalog();
    // Explicit [[app]] entries win over `protected` wildcards.
    if let Some(rule) = cat.apps.iter().find(|r| wildcard_match(&r.package_pattern, name)) {
        let group = if rule.presets.recommended {
            Category::Bloat
        } else {
            Category::Optional
        };
        return Classification {
            category: group,
            protected: false,
            friendly: rule.name.clone(),
            app_category: rule.category.clone(),
            description: rule.description.clone(),
            risk: rule.risk_level,
            reinstallable: rule.reinstallable_via_store,
            presets: rule.presets,
            in_catalog: true,
        };
    }

    let protected = system_signed || cat.protected.iter().any(|p| wildcard_match(p, name));
    Classification {
        category: Category::Other,
        protected,
        friendly: name.to_string(),
        app_category: if protected { "Windows component".into() } else { "Installed app".into() },
        description: if protected {
            "Core Windows component, framework, or media codec protected from removal.".into()
        } else {
            "Unlisted Microsoft Store / AppX package installed on this PC.".into()
        },
        risk: if protected { RiskLevel::Critical } else { RiskLevel::Moderate },
        reinstallable: true,
        presets: PresetFlags::default(),
        in_catalog: false,
    }
}

/// Compact classification signature retained for convenience and tests.
pub fn classify(name: &str, system_signed: bool) -> (Category, bool, String) {
    let c = classify_detailed(name, system_signed);
    (c.category, c.protected, c.friendly)
}

pub fn list() -> Result<Vec<AppxPackage>, String> {
    if !cfg!(windows) {
        return Ok(Vec::new());
    }
    let out = crate::sys::powershell(
        "$ErrorActionPreference='Stop'; Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.NonRemovable } | \
         Select-Object Name, PackageFullName, @{n='Version';e={[string]$_.Version}}, @{n='Sig';e={[string]$_.SignatureKind}} | ConvertTo-Json -Compress",
    )?;
    let mut pkgs: Vec<AppxPackage> = crate::sys::json_list(&out)
        .iter()
        .filter_map(|v| {
            let name = v["Name"].as_str()?.to_string();
            let c = classify_detailed(&name, v["Sig"].as_str() == Some("System"));
            Some(AppxPackage {
                full_name: v["PackageFullName"].as_str()?.to_string(),
                version: v["Version"].as_str().unwrap_or("").to_string(),
                name,
                category: c.category,
                protected: c.protected,
                friendly: c.friendly,
                app_category: c.app_category,
                description: c.description,
                risk: c.risk,
                reinstallable: c.reinstallable,
                presets: c.presets,
                in_catalog: c.in_catalog,
            })
        })
        .collect();
    pkgs.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| a.risk.cmp(&b.risk))
            .then_with(|| a.friendly.to_ascii_lowercase().cmp(&b.friendly.to_ascii_lowercase()))
    });
    Ok(pkgs)
}

/// Preview the exact PowerShell removal commands for a set of packages.
pub fn preview_remove_commands(pkgs: &[AppxPackage], deprovision: bool) -> Vec<String> {
    let mut cmds = Vec::new();
    for p in pkgs {
        cmds.push(format!("Remove-AppxPackage -Package {}", crate::sys::ps_quote(&p.full_name)));
        if deprovision {
            cmds.push(format!(
                "Get-AppxProvisionedPackage -Online | Where-Object DisplayName -eq {} | Remove-AppxProvisionedPackage -Online",
                crate::sys::ps_quote(&p.name)
            ));
        }
    }
    cmds
}

/// Remove packages with explicit critical-unlock enforcement and optional log streaming.
pub fn remove_with_options(
    pkgs: &[AppxPackage],
    deprovision: bool,
    unlock_critical: bool,
    mut log: impl FnMut(String),
) -> Vec<(String, String)> {
    let mut errors = Vec::new();
    for p in pkgs {
        if p.protected {
            let msg = "protected Windows component".to_string();
            log(format!("  [skipped] {}: {msg}", p.friendly));
            errors.push((p.friendly.clone(), msg));
            continue;
        }
        if p.risk == RiskLevel::Critical && !unlock_critical {
            let msg = "critical built-in app (enable Unlock Critical Removals)".to_string();
            log(format!("  [skipped] {}: {msg}", p.friendly));
            errors.push((p.friendly.clone(), msg));
            continue;
        }
        let mut script = format!(
            "$ErrorActionPreference='Stop'; Remove-AppxPackage -Package {}",
            crate::sys::ps_quote(&p.full_name)
        );
        log(format!("  > Remove-AppxPackage -Package {}", crate::sys::ps_quote(&p.full_name)));
        if deprovision {
            let deprov = format!(
                "Get-AppxProvisionedPackage -Online | Where-Object DisplayName -eq {} | \
                 Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Out-Null",
                crate::sys::ps_quote(&p.name)
            );
            log(format!("  > {deprov}"));
            script.push_str("; ");
            script.push_str(&deprov);
        }
        if let Err(e) = crate::sys::powershell(&script) {
            log(format!("  [error] {}: {e}", p.friendly));
            errors.push((p.friendly.clone(), e));
        } else {
            log(format!("  [ok] Removed {}", p.friendly));
        }
    }
    errors
}

/// Remove packages for the current user, optionally also for new users (deprovision).
pub fn remove(pkgs: &[AppxPackage], deprovision: bool) -> Vec<(String, String)> {
    remove_with_options(pkgs, deprovision, false, |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_and_precedence() {
        assert_eq!(classify("Microsoft.BingWeather", false).0, Category::Bloat);
        assert_eq!(classify("king.com.CandyCrushSaga", false).0, Category::Bloat);
        assert_eq!(classify("Microsoft.GamingApp", false).0, Category::Optional);

        // Explicit [[app]] overrides protected `MicrosoftWindows.Client.*` for Widgets.
        let widgets = classify_detailed("MicrosoftWindows.Client.WebExperience", false);
        assert_eq!(widgets.category, Category::Optional);
        assert!(!widgets.protected);
        assert!(widgets.presets.extreme);

        // Other MicrosoftWindows.Client.* remain protected.
        let cbs = classify_detailed("MicrosoftWindows.Client.CBS", false);
        assert!(cbs.protected);

        // Critical built-in tools are in_catalog with RiskLevel::Critical (locked until unlocked).
        let store = classify_detailed("Microsoft.WindowsStore", false);
        assert_eq!(store.risk, RiskLevel::Critical);
        assert!(!store.reinstallable);
        assert!(store.description.contains("wsreset -i"));
        let photos = classify_detailed("Microsoft.Windows.Photos", false);
        assert_eq!(photos.risk, RiskLevel::Critical);

        // Permanently protected components cannot be unlocked.
        assert!(classify("Microsoft.HEVCVideoExtension", false).1);
        assert!(classify("Microsoft.DesktopAppInstaller", false).1);
        assert!(classify("Microsoft.SecHealthUI", false).1);
        assert!(classify("SomeVendor.SystemThing", true).1);
        assert!(!classify("SomeVendor.Game", false).1);
    }
}
