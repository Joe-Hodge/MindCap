#![cfg(target_os = "windows")]

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use winreg::enums::*;
use winreg::RegKey;

pub fn start_detector(app: AppHandle) {
    let mut targets_set = HashSet::new();
    // Use lower case for ease of checking
    targets_set.insert("zoom.exe");
    targets_set.insert("teams.exe");
    targets_set.insert("msteams.exe");
    targets_set.insert("ms-teams.exe");
    targets_set.insert("webexmeetings.exe");
    targets_set.insert("slack.exe");
    targets_set.insert("discord.exe");

    tauri::async_runtime::spawn(async move {
        let mut debouncer: HashMap<String, Instant> = HashMap::new();
        let timeout = Duration::from_secs(60 * 15); // Prompt at most once every 15 minutes per app
        let mut interval = tokio::time::interval(Duration::from_secs(5));

        loop {
            interval.tick().await;

            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let mut detected_apps = Vec::new();

            // Check NonPackaged desktop apps
            if let Ok(mic_key) = hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged") {
                for app_name_res in mic_key.enum_keys().map(|x| x.unwrap_or_default()) {
                    if app_name_res.is_empty() { continue; }
                    let app_name_lower = app_name_res.to_lowercase();

                    if let Ok(app_key) = mic_key.open_subkey(&app_name_res) {
                        if let Ok(stop_time) = app_key.get_value::<u64, _>("LastUsedTimeStop") {
                            if stop_time == 0 {
                                // Extract just the executable name if it's a full path. Registry often stores the exact path.
                                let exe_name = if let Some(idx) = app_name_lower.rfind('#') {
                                    // Sometimes stored as path#to#zoom.exe
                                    &app_name_lower[idx + 1..]
                                } else if let Some(idx) = app_name_lower.rfind('\\') {
                                    &app_name_lower[idx + 1..]
                                } else {
                                    &app_name_lower
                                };
                                detected_apps.push(exe_name.to_string());
                            }
                        }
                    }
                }
            }

            // Check Packaged UWP apps
            if let Ok(mic_key) = hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone") {
                for app_name_res in mic_key.enum_keys().map(|x| x.unwrap_or_default()) {
                    if app_name_res.is_empty() || app_name_res.to_lowercase() == "nonpackaged" { continue; }
                    let app_name_lower = app_name_res.to_lowercase();

                    if let Ok(app_key) = mic_key.open_subkey(&app_name_res) {
                        if let Ok(stop_time) = app_key.get_value::<u64, _>("LastUsedTimeStop") {
                            if stop_time == 0 {
                                if app_name_lower.contains("msteams") || app_name_lower.contains("teams") {
                                    detected_apps.push("msteams.exe".to_string());
                                } else {
                                    detected_apps.push(app_name_lower.clone());
                                }
                            }
                        }
                    }
                }
            }

            for target in targets_set.iter() {
                if detected_apps.iter().any(|d| d.contains(*target)) {
                    let now = Instant::now();
                    let last_prompt = debouncer.get(*target).copied().unwrap_or_else(|| {
                        now.checked_sub(timeout).unwrap() - Duration::from_secs(1)
                    });

                    if now.duration_since(last_prompt) > timeout {
                        debouncer.insert(target.to_string(), now);

                        let display_name = target.trim_end_matches(".exe").to_string();
                        let mut chars = display_name.chars();
                        let display_name = match chars.next() {
                            None => String::new(),
                            Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
                        };

                        log::info!(
                            "Meeting detected via active microphone stream: {}",
                            display_name
                        );
                        let _ = app.emit("meeting-detected", display_name.clone());
                        crate::commands::show_meeting_toast(&app, &display_name);
                    }
                }
            }
        }
    });
}
