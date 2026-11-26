
#[tauri::command]
pub fn get_available_lenses() -> Result<serde_json::Value, String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let lenses_dir = app_data.join("models").join("lenses");
    let _ = std::fs::create_dir_all(&lenses_dir);
    
    let mut lenses = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&lenses_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".gguf") {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                lenses.push(serde_json::json!({
                    "filename": name,
                    "size_bytes": size,
                    "display_name": name.replace(".gguf", "").replace("-", " ").replace("_", " "),
                }));
            }
        }
    }
    
    let active = std::fs::read_to_string(storage::config_path(&app_data)).ok()
        .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
        .and_then(|c| c.get("lenses").and_then(|l| l.get("active")).and_then(|a| a.as_str()).map(str::to_string))
        .unwrap_or_default();
    
    Ok(serde_json::json!({ "lenses": lenses, "active": active }))
}

#[tauri::command]
pub fn set_active_lens(filename: String) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let config_path = storage::config_path(&app_data);
    
    let mut config: serde_json::Value = std::fs::read_to_string(&config_path)
        .ok()
        .and_then(|c| serde_json::from_str(&c).ok())
        .unwrap_or(serde_json::json!({}));
    
    if config.get("lenses").is_none() {
        config["lenses"] = serde_json::json!({});
    }
    config["lenses"]["active"] = serde_json::json!(filename);
    
    let file = std::fs::File::create(&config_path).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(file, &config).map_err(|e| e.to_string())?;
    
    log::info!("Active lens set to: {}", filename);
    Ok(())
}

