use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

fn resolve_app_data_dir(override_dir: Option<std::ffi::OsString>, default: PathBuf) -> PathBuf {
    override_dir.map(PathBuf::from).unwrap_or(default)
}

fn validate_app_data_dir(dir: &Path, explicit_override: bool) -> Result<()> {
    if explicit_override && !dir.is_absolute() {
        anyhow::bail!("MINDCAP_DATA_DIR must be an absolute path");
    }
    Ok(())
}

pub fn app_data_dir() -> Result<PathBuf> {
    let default = dirs::data_dir()
        .context("Could not find app data dir")?
        .join("MindCap");
    let override_dir = std::env::var_os("MINDCAP_DATA_DIR");
    let dir = resolve_app_data_dir(override_dir.clone(), default);
    validate_app_data_dir(&dir, override_dir.is_some())?;
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn models_dir(app_data: &Path) -> PathBuf {
    // In Pro mode, models are downloaded to AppData
    app_data.join("models")
}

pub fn recordings_dir(app_data: &Path) -> Result<PathBuf> {
    let dir = app_data.join("recordings");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn ledger_dir(app_data: &Path) -> Result<PathBuf> {
    let dir = app_data.join("ledger");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn config_path(app_data: &Path) -> PathBuf {
    app_data.join("config.json")
}

pub fn transcript_path(app_data: &Path, session_id: &str) -> PathBuf {
    app_data
        .join("recordings")
        .join(format!("{}_transcript.txt", session_id))
}

pub fn live_draft_transcript_path(app_data: &Path, session_id: &str) -> PathBuf {
    app_data
        .join("recordings")
        .join(format!("{}_transcript.live.txt", session_id))
}

pub fn quality_transcript_path(app_data: &Path, session_id: &str) -> PathBuf {
    app_data
        .join("recordings")
        .join(format!("{}_transcript.quality.txt", session_id))
}

pub fn notes_path(app_data: &Path, session_id: &str) -> PathBuf {
    app_data
        .join("recordings")
        .join(format!("{}_notes.md", session_id))
}

pub fn slides_path(app_data: &Path, session_id: &str) -> PathBuf {
    app_data
        .join("recordings")
        .join(format!("{}_slides.json", session_id))
}

pub fn write_transcript(app_data: &Path, session_id: &str, transcript: &str) -> Result<()> {
    let path = transcript_path(app_data, session_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, transcript)?;
    Ok(())
}

pub fn read_transcript(app_data: &Path, session_id: &str) -> String {
    fs::read_to_string(transcript_path(app_data, session_id)).unwrap_or_default()
}

pub fn write_live_draft_transcript(
    app_data: &Path,
    session_id: &str,
    transcript: &str,
) -> Result<()> {
    let path = live_draft_transcript_path(app_data, session_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, transcript)?;
    Ok(())
}

pub fn read_live_draft_transcript(app_data: &Path, session_id: &str) -> String {
    fs::read_to_string(live_draft_transcript_path(app_data, session_id)).unwrap_or_default()
}

pub fn write_quality_transcript(app_data: &Path, session_id: &str, transcript: &str) -> Result<()> {
    let path = quality_transcript_path(app_data, session_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, transcript)?;
    Ok(())
}

pub fn read_quality_transcript(app_data: &Path, session_id: &str) -> String {
    fs::read_to_string(quality_transcript_path(app_data, session_id)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_data_dir_wins_over_platform_default() {
        let explicit = PathBuf::from(r"C:\MindCap-Test\profile");
        let default = PathBuf::from(r"C:\Users\Example\AppData\Roaming\MindCap");

        assert_eq!(
            resolve_app_data_dir(Some(explicit.clone().into_os_string()), default),
            explicit
        );
    }

    #[test]
    fn missing_override_uses_platform_default() {
        let default = PathBuf::from(r"C:\Users\Example\AppData\Roaming\MindCap");
        assert_eq!(resolve_app_data_dir(None, default.clone()), default);
    }

    #[test]
    fn invalid_explicit_data_dir_is_rejected_without_fallback() {
        let invalid = PathBuf::from(r"relative\demo-profile");
        let error = validate_app_data_dir(&invalid, true).expect_err("relative override must fail");

        assert_eq!(
            error.to_string(),
            "MINDCAP_DATA_DIR must be an absolute path"
        );
    }

    #[test]
    fn transcript_variant_paths_are_distinct() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app_data = dir.path();

        assert_ne!(
            transcript_path(app_data, "s1"),
            live_draft_transcript_path(app_data, "s1")
        );
        assert_ne!(
            transcript_path(app_data, "s1"),
            quality_transcript_path(app_data, "s1")
        );
        assert_ne!(
            live_draft_transcript_path(app_data, "s1"),
            quality_transcript_path(app_data, "s1")
        );
    }

    #[test]
    fn write_and_read_live_draft_transcript() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app_data = dir.path();

        write_live_draft_transcript(app_data, "s1", "Speaker: draft").expect("write draft");

        assert_eq!(read_live_draft_transcript(app_data, "s1"), "Speaker: draft");
        assert_eq!(read_transcript(app_data, "s1"), "");
    }

    #[test]
    fn write_and_read_quality_transcript() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app_data = dir.path();

        write_quality_transcript(app_data, "s1", "Speaker: quality").expect("write quality");

        assert_eq!(read_quality_transcript(app_data, "s1"), "Speaker: quality");
        assert_eq!(read_transcript(app_data, "s1"), "");
    }
}

pub fn write_notes(app_data: &Path, session_id: &str, notes: &str) -> Result<()> {
    let path = notes_path(app_data, session_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, notes)?;
    Ok(())
}

pub fn read_notes(app_data: &Path, session_id: &str) -> String {
    fs::read_to_string(notes_path(app_data, session_id)).unwrap_or_default()
}

pub fn write_slides(app_data: &Path, session_id: &str, slides_json: &str) -> Result<()> {
    let path = slides_path(app_data, session_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, slides_json)?;
    Ok(())
}

pub fn read_slides(app_data: &Path, session_id: &str) -> String {
    fs::read_to_string(slides_path(app_data, session_id)).unwrap_or_default()
}

pub fn delete_session_artifacts(app_data: &Path, session_id: &str) -> Result<()> {
    let recordings = recordings_dir(app_data)?;
    let known_paths = [
        recordings.join(format!("{}_mic.wav", session_id)),
        recordings.join(format!("{}_sys.wav", session_id)),
        recordings.join(format!("{}_mixed.wav", session_id)),
        recordings.join(format!("{}.wav", session_id)),
        transcript_path(app_data, session_id),
        live_draft_transcript_path(app_data, session_id),
        quality_transcript_path(app_data, session_id),
        notes_path(app_data, session_id),
        slides_path(app_data, session_id),
    ];

    for path in known_paths {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }

    Ok(())
}

/// Sync .gguf model files from a dev "drop zone" folder into the app models directory.
/// Files are only copied if they don't already exist (no overwrite of existing models).
/// This lets developers drop GGUF files into a workspace `Models/` folder and have
/// them automatically appear in the app on next boot.
pub fn sync_dev_models(source_dir: &Path, app_data: &Path) -> Result<usize> {
    if !source_dir.exists() {
        return Ok(0);
    }

    let target = models_dir(app_data);
    fs::create_dir_all(&target)?;

    let mut synced = 0;
    for entry in fs::read_dir(source_dir)?.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("gguf") {
                    let filename = path.file_name().unwrap();
                    let dest = target.join(filename);
                    if !dest.exists() {
                        log::info!("Syncing dev model: {:?} -> {:?}", path, dest);
                        fs::copy(&path, &dest)?;
                        synced += 1;
                    }
                }
            }
        }
    }

    Ok(synced)
}
