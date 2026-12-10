//! Releases Win+V from the shell so the app can register it as a normal
//! global shortcut.
//!
//! Explorer owns Win+V (the clipboard-history panel), and RegisterHotKey
//! cannot take a hotkey the shell owns. Windows lets an app opt out of shell
//! hotkeys through `HKCU\...\Explorer\Advanced\DisabledHotkeys`; Explorer
//! reads that value once at startup, so the handover only takes effect after
//! a reboot — hence the restart prompt in the UI.

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::GlobalShortcutExt;

#[cfg(target_os = "windows")]
const ADVANCED_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";
#[cfg(target_os = "windows")]
const VALUE_NAME: &str = "DisabledHotkeys";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuperVStatus {
    /// `DisabledHotkeys` already lists V, so the next Explorer start releases it.
    pub registry_disabled: bool,
    /// RegisterHotKey can take Win+V right now (free, or already held by us).
    pub available: bool,
}

/// Merge V into a `DisabledHotkeys` string (or out of it) without touching any
/// other letters the user or another tool put there.
fn with_v(current: &str, disabled: bool) -> String {
    let mut letters: String = current.chars().filter(|c| !c.eq_ignore_ascii_case(&'V')).collect();
    if disabled {
        letters.push('V');
    }
    letters
}

#[cfg(target_os = "windows")]
fn read_disabled_hotkeys() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(ADVANCED_KEY)
        .ok()?
        .get_value::<String, _>(VALUE_NAME)
        .ok()
}

fn registry_disables_v() -> bool {
    #[cfg(target_os = "windows")]
    {
        read_disabled_hotkeys()
            .map(|value| value.chars().any(|c| c.eq_ignore_ascii_case(&'V')))
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
fn write_v_disabled(disabled: bool) -> Result<bool, String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(ADVANCED_KEY)
        .map_err(|err| err.to_string())?;
    let current = key.get_value::<String, _>(VALUE_NAME).unwrap_or_default();
    let updated = with_v(&current, disabled);
    if updated != current {
        key.set_value(VALUE_NAME, &updated)
            .map_err(|err| err.to_string())?;
    }
    let confirmed = key.get_value::<String, _>(VALUE_NAME).unwrap_or_default();
    let confirmed_disabled = confirmed.chars().any(|c| c.eq_ignore_ascii_case(&'V'));
    if confirmed_disabled != disabled {
        return Err(format!(
            "Windows kept the previous DisabledHotkeys value (expected V listed: {}, got \"{}\")",
            disabled, confirmed
        ));
    }
    Ok(confirmed_disabled)
}

/// Reports whether the shell still owns Win+V and whether the registry already
/// asks Explorer to release it. The availability check registers the real
/// hotkey and immediately unregisters it, mirroring `probe_shortcut_available`.
#[tauri::command]
pub async fn super_v_status(app: AppHandle) -> Result<SuperVStatus, String> {
    let registry_disabled = registry_disables_v();
    let available = match "Super+V".parse::<tauri_plugin_global_shortcut::Shortcut>() {
        Ok(parsed) => {
            let manager = app.global_shortcut();
            if manager.is_registered(parsed) {
                true
            } else {
                match manager.register(parsed) {
                    Ok(()) => {
                        let _ = manager.unregister(parsed);
                        true
                    }
                    Err(_) => false,
                }
            }
        }
        Err(_) => false,
    };
    Ok(SuperVStatus {
        registry_disabled,
        available,
    })
}

/// Adds V to Explorer's DisabledHotkeys. Takes effect after the next reboot.
#[tauri::command]
pub fn disable_super_v_hotkey() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        write_v_disabled(true)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Windows only".to_string())
    }
}

/// Restarts Windows after a short grace period. Only reached from the explicit
/// "restart now" choice in the Win+V handover prompt.
#[tauri::command]
pub fn restart_system() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("shutdown")
            .args(["/r", "/t", "10"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|err| err.to_string())?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Windows only".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::with_v;

    #[test]
    fn adds_v_to_empty_value() {
        assert_eq!(with_v("", true), "V");
    }

    #[test]
    fn keeps_other_letters_when_adding() {
        assert_eq!(with_v("AZ", true), "AZV");
    }

    #[test]
    fn does_not_duplicate_v() {
        assert_eq!(with_v("V", true), "V");
        assert_eq!(with_v("AVZ", true), "AZV");
    }

    #[test]
    fn removes_v_case_insensitively() {
        assert_eq!(with_v("AvZ", false), "AZ");
        assert_eq!(with_v("V", false), "");
    }
}
