use reqwest::header::{HeaderMap, HeaderValue, RANGE};
use reqwest::Client;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;

#[derive(Clone, Serialize)]
pub struct DownloadProgress {
    pub filename: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percentage: f64,
}

#[derive(Clone, Serialize)]
pub struct DownloadResult {
    pub success: bool,
    pub message: String,
    pub final_path: Option<String>,
}

fn get_models_dir() -> Result<PathBuf, String> {
    let app_data = dirs::data_dir().ok_or("Could not find app data directory")?;
    let models_dir = app_data.join("MindCap").join("models");
    Ok(models_dir)
}

pub fn get_partial_file_path(filename: &str) -> Result<PathBuf, String> {
    Ok(get_models_dir()?.join(format!("{}.part", filename)))
}

pub fn get_final_file_path(filename: &str) -> Result<PathBuf, String> {
    Ok(get_models_dir()?.join(filename))
}

pub async fn check_partial_size(path: &Path) -> u64 {
    if let Ok(metadata) = tokio::fs::metadata(path).await {
        metadata.len()
    } else {
        0
    }
}

pub fn build_headers(partial_size: u64) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if partial_size > 0 {
        let range_val = format!("bytes={}-", partial_size);
        if let Ok(val) = HeaderValue::from_str(&range_val) {
            headers.insert(RANGE, val);
        }
    }
    headers
}

#[tauri::command]
pub async fn download_model(
    app: AppHandle,
    url: String,
    filename: String,
) -> Result<DownloadResult, String> {
    let models_dir = get_models_dir()?;
    if !models_dir.exists() {
        tokio::fs::create_dir_all(&models_dir)
            .await
            .map_err(|e| format!("Failed to create models directory: {}", e))?;
    }

    let final_path = get_final_file_path(&filename)?;
    if final_path.exists() {
        return Ok(DownloadResult {
            success: true,
            message: "File already exists. Download skipped.".to_string(),
            final_path: Some(final_path.to_string_lossy().to_string()),
        });
    }

    let part_path = get_partial_file_path(&filename)?;
    let partial_size = check_partial_size(&part_path).await;

    let client = Client::new();
    let headers = build_headers(partial_size);

    let response = client
        .get(&url)
        .headers(headers)
        .send()
        .await
        .map_err(|e| format!("Network request failed: {}", e))?;

    if !response.status().is_success() {
        // HTTP 416 means Range Not Satisfiable, likely meaning file is fully downloaded
        if response.status().as_u16() == 416 {
            // Assume completion, move file
            let _ = tokio::fs::rename(&part_path, &final_path).await;
            return Ok(DownloadResult {
                success: true,
                message: "Download resumed and completed.".to_string(),
                final_path: Some(final_path.to_string_lossy().to_string()),
            });
        }
        return Err(format!("Server returned HTTP {}", response.status()));
    }

    let total_unresumed_size = response.content_length().unwrap_or(0);
    // If the server supports standard byte range, 206 Partial Content is sent.
    // total_content_length is the remaining bytes if resumed, or full file if new.
    let total_bytes = partial_size + total_unresumed_size;

    let mut downloaded_bytes = partial_size;
    let mut out_file = OpenOptions::new()
        .create(true)
        .append(true) // Append allows us to continue where we left off
        .open(&part_path)
        .await
        .map_err(|e| format!("Failed to open partial file: {}", e))?;

    let mut last_percentage_emitted = 0.0;

    // We use futures_util to stream chunk processing without full-buffer allocations
    use futures_util::StreamExt;

    let mut stream = response.bytes_stream();
    while let Some(item) = stream.next().await {
        let chunk = item.map_err(|e| format!("Error reading stream chunk: {}", e))?;
        out_file
            .write_all(&chunk)
            .await
            .map_err(|e| format!("Error writing to disk: {}", e))?;

        downloaded_bytes += chunk.len() as u64;

        let percentage = if total_bytes > 0 {
            (downloaded_bytes as f64 / total_bytes as f64) * 100.0
        } else {
            0.0
        };

        // Throttle updates to UI (every ~1% change) to prevent IPC flooding
        if percentage - last_percentage_emitted >= 0.5 || downloaded_bytes == total_bytes {
            last_percentage_emitted = percentage;

            let progress = DownloadProgress {
                filename: filename.clone(),
                downloaded_bytes,
                total_bytes,
                percentage,
            };

            let _ = app.emit("download-progress", progress);
        }
    }

    // Flush to OS disk buffers before renaming
    let _ = out_file.flush().await;
    drop(out_file);

    // Final rename action
    tokio::fs::rename(&part_path, &final_path)
        .await
        .map_err(|e| format!("Failed renaming .part to final model file: {}", e))?;

    Ok(DownloadResult {
        success: true,
        message: "Download complete".to_string(),
        final_path: Some(final_path.to_string_lossy().to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_headers_no_resume() {
        let headers = build_headers(0);
        assert!(!headers.contains_key(reqwest::header::RANGE));
    }

    #[test]
    fn test_build_headers_with_resume() {
        // Assert that if the file is 1000 bytes large, we ask for bytes=1000-
        let headers = build_headers(1000);
        assert!(headers.contains_key(reqwest::header::RANGE));
        assert_eq!(headers.get(reqwest::header::RANGE).unwrap(), "bytes=1000-");
    }
}
