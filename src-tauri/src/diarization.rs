// diarization.rs — Real-time speaker clustering engine
//
// Uses Online Leader-Follower incremental cosine-similarity tracking.
// Each speaker is represented by an L2-normalized centroid (256-d vector)
// that adapts over time via Exponential Moving Average (EMA).

// Live Voice DNA is currently parked because the WeSpeaker ORT runtime conflicts
// with Sherpa-ONNX during recording. Profile management commands still use this
// module, so keep the dormant clustering path compiled without dead-code noise.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::path::Path;

const SIMILARITY_THRESHOLD: f32 = 0.65; // High confidence threshold to prevent cross-speaker contamination
const NAMED_SIMILARITY_THRESHOLD: f32 = 0.80; // Cross-session named matches must be very strong.
const STICKY_RECENT_THRESHOLD: f32 = 0.72; // Keep the recent speaker only when similarity is still convincingly close.
const EMA_ALPHA: f32 = 0.15; // 15% new audio, 85% history

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SpeakerProfile {
    pub id: String,
    pub name: Option<String>,
    pub centroid: Vec<f32>,
    pub sample_count: usize,
}

pub struct DiarizationEngine {
    pub profiles: Vec<SpeakerProfile>,
    next_id: usize,
    last_match: Option<String>,
}

impl DiarizationEngine {
    pub fn new(persisted_profiles: Vec<SpeakerProfile>) -> Self {
        Self {
            profiles: persisted_profiles,
            next_id: 1,
            last_match: None,
        }
    }

    fn profile_label(profile: &SpeakerProfile) -> String {
        profile.name.clone().unwrap_or_else(|| profile.id.clone())
    }

    /// Load persisted speaker profiles from disk.
    pub fn load_profiles(app_data: &Path) -> Vec<SpeakerProfile> {
        let path = app_data.join("voice_profiles.json");
        if !path.exists() {
            return Vec::new();
        }
        match std::fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(e) => {
                log::warn!("Failed to load voice profiles: {}", e);
                Vec::new()
            }
        }
    }

    /// Load only human-confirmed speaker identities for reuse across sessions.
    /// Anonymous auto-generated labels like `Speaker 6` stay session-local and
    /// should not bias future diarization passes.
    pub fn load_named_profiles(app_data: &Path) -> Vec<SpeakerProfile> {
        Self::load_profiles(app_data)
            .into_iter()
            .filter(|profile| {
                profile
                    .name
                    .as_ref()
                    .map(|name| !name.trim().is_empty())
                    .unwrap_or(false)
            })
            .collect()
    }

    /// Persist current speaker profiles to disk.
    pub fn save_profiles(&self, app_data: &Path) {
        let path = app_data.join("voice_profiles.json");

        // Mid-session UI renames update the disk directly but bypass the in-memory engine.
        // We load the latest disk state and merge the human names into our current memory representations
        // before saving, so we don't accidentally overwrite "Tony" with `None`.
        let existing = Self::load_profiles(app_data);
        let mut to_save = self.profiles.clone();

        for profile in &mut to_save {
            if profile.name.is_none() {
                if let Some(disk_p) = existing.iter().find(|e| {
                    e.id == profile.id
                        || existing
                            .iter()
                            .any(|e| e.name.as_ref() == Some(&profile.id))
                }) {
                    profile.name = disk_p.name.clone();
                }
            }
        }

        match serde_json::to_string_pretty(&to_save) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, json) {
                    log::error!("Failed to save voice profiles: {}", e);
                }
            }
            Err(e) => log::error!("Failed to serialize voice profiles: {}", e),
        }
    }

    /// L2 normalize a vector in-place.
    fn l2_normalize(vec: &mut [f32]) {
        let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 1e-10 {
            vec.iter_mut().for_each(|x| *x /= norm);
        }
    }

    /// Ingests a new embedding, updates centroids, returns the Speaker ID/Name.
    pub fn process_embedding(&mut self, mut embedding: Vec<f32>) -> String {
        Self::l2_normalize(&mut embedding);

        let mut best_match: Option<usize> = None;
        let mut max_sim: f32 = -1.0;

        // Cosine similarity = dot product for L2-normalized vectors
        for (idx, profile) in self.profiles.iter().enumerate() {
            let sim: f32 = profile
                .centroid
                .iter()
                .zip(embedding.iter())
                .map(|(a, b)| a * b)
                .sum();
            if sim > max_sim {
                max_sim = sim;
                best_match = Some(idx);
            }
        }

        if let Some(idx) = best_match {
            let profile = &self.profiles[idx];
            let profile_label = Self::profile_label(profile);
            let is_recent_match = self.last_match.as_deref() == Some(profile_label.as_str());
            let accept_threshold = if profile.name.is_some() {
                if is_recent_match {
                    STICKY_RECENT_THRESHOLD
                } else {
                    NAMED_SIMILARITY_THRESHOLD
                }
            } else if is_recent_match {
                (SIMILARITY_THRESHOLD - 0.05).max(0.60)
            } else {
                SIMILARITY_THRESHOLD
            };

            if max_sim >= accept_threshold {
                let profile = &mut self.profiles[idx];

                // Exponential Moving Average to adapt centroid
                // Only apply EMA adaptation if the speaker is NOT explicitly named
                let alpha = if profile.name.is_some() {
                    0.0
                } else {
                    EMA_ALPHA
                };

                for (c, e) in profile.centroid.iter_mut().zip(embedding.iter()) {
                    *c = (*c * (1.0 - alpha)) + (e * alpha);
                }
                Self::l2_normalize(&mut profile.centroid);
                profile.sample_count += 1;

                let label = Self::profile_label(profile);
                self.last_match = Some(label.clone());

                log::debug!(
                    "Diarization: matched {} (sim={:.3}, threshold={:.3}, samples={})",
                    label,
                    max_sim,
                    accept_threshold,
                    profile.sample_count
                );

                return label;
            }
        }

        // No match — create a new speaker profile
        let new_id = loop {
            let cand = format!("Speaker {}", self.next_id);
            self.next_id += 1;
            if !self
                .profiles
                .iter()
                .any(|p| p.id == cand || p.name.as_deref() == Some(&cand))
            {
                break cand;
            }
        };

        log::info!(
            "Diarization: new speaker detected -> {} (best_sim={:.3})",
            new_id,
            max_sim
        );

        self.profiles.push(SpeakerProfile {
            id: new_id.clone(),
            name: None,
            centroid: embedding,
            sample_count: 1,
        });

        self.last_match = Some(new_id.clone());

        new_id
    }

    /// Rename a speaker (called from Tauri UI).
    pub fn rename_speaker(&mut self, old_id: &str, new_name: &str) -> bool {
        for profile in &mut self.profiles {
            if profile.id == old_id || profile.name.as_deref() == Some(old_id) {
                profile.name = Some(new_name.to_string());
                log::info!("Diarization: renamed '{}' -> '{}'", old_id, new_name);
                return true;
            }
        }
        false
    }

    /// Merge two speakers — absorb source into target, delete source.
    pub fn merge_speakers(&mut self, source_id: &str, target_id: &str) -> bool {
        let source_idx = self
            .profiles
            .iter()
            .position(|p| p.id == source_id || p.name.as_deref() == Some(source_id));
        let target_idx = self
            .profiles
            .iter()
            .position(|p| p.id == target_id || p.name.as_deref() == Some(target_id));

        if let (Some(si), Some(ti)) = (source_idx, target_idx) {
            if si == ti {
                return false;
            }

            // Weighted average of centroids
            let source = self.profiles[si].clone();
            let target = &mut self.profiles[ti];

            let total = (source.sample_count + target.sample_count) as f32;
            let sw = source.sample_count as f32 / total;
            let tw = target.sample_count as f32 / total;

            for (c, s) in target.centroid.iter_mut().zip(source.centroid.iter()) {
                *c = (*c * tw) + (s * sw);
            }
            Self::l2_normalize(&mut target.centroid);
            target.sample_count += source.sample_count;

            self.profiles.remove(si);

            log::info!("Diarization: merged '{}' into '{}'", source_id, target_id);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_named_profiles_filters_anonymous_speakers() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = vec![
            SpeakerProfile {
                id: "Speaker 6".to_string(),
                name: None,
                centroid: vec![0.1, 0.2],
                sample_count: 1,
            },
            SpeakerProfile {
                id: "Speaker 7".to_string(),
                name: Some("Rory Stewart".to_string()),
                centroid: vec![0.3, 0.4],
                sample_count: 2,
            },
        ];

        std::fs::write(
            dir.path().join("voice_profiles.json"),
            serde_json::to_string(&profiles).unwrap(),
        )
        .unwrap();

        let loaded = DiarizationEngine::load_named_profiles(dir.path());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name.as_deref(), Some("Rory Stewart"));
    }
}
