use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize, serde::Serialize, Debug, Clone, PartialEq)]
pub struct WordEntry {
    pub w: String,
    pub start: f64,
    pub end: f64,
    pub conf: f64,
}

#[derive(serde::Deserialize, serde::Serialize, Debug, Clone)]
pub struct ChunkResult {
    pub text: String,
    pub words: Vec<WordEntry>,
}

#[derive(serde::Serialize, Debug, Clone)]
pub struct StitchedTranscript {
    pub text: String,
    pub words: Vec<WordEntry>,
}

/// Slices a 16kHz mono WAV file into overlapping chunks.
/// Returns a vector of tuples: (chunk_wav_path, start_time_offset_secs, end_time_offset_secs)
pub fn segment_audio(
    wav_path: &Path,
    temp_dir: &Path,
    chunk_duration_secs: f64,
    overlap_secs: f64,
) -> Result<Vec<(PathBuf, f64, f64)>> {
    let mut reader = hound::WavReader::open(wav_path)
        .map_err(|e| anyhow!("Failed to open WAV: {}", e))?;
    let spec = reader.spec();
    
    if spec.channels != 1 || spec.sample_rate != 16000 {
        return Err(anyhow!("Input WAV must be 16kHz mono"));
    }

    let samples: Vec<i16> = reader
        .samples::<i16>()
        .collect::<Result<_, _>>()
        .map_err(|e| anyhow!("Failed to read samples: {}", e))?;

    let sample_rate = spec.sample_rate as usize;
    let chunk_samples = (chunk_duration_secs * sample_rate as f64) as usize;
    let overlap_samples = (overlap_secs * sample_rate as f64) as usize;
    let step_samples = chunk_samples.saturating_sub(overlap_samples);

    if step_samples == 0 {
        return Err(anyhow!("Overlap cannot be larger than chunk duration"));
    }

    let mut results = Vec::new();
    let mut start_idx = 0;
    let mut chunk_idx = 0;

    while start_idx < samples.len() {
        let end_idx = (start_idx + chunk_samples).min(samples.len());
        let chunk_data = &samples[start_idx..end_idx];

        let chunk_path = temp_dir.join(format!("chunk_{}.wav", chunk_idx));
        let mut writer = hound::WavWriter::create(&chunk_path, spec)
            .map_err(|e| anyhow!("Failed to create chunk WAV: {}", e))?;
        
        for &sample in chunk_data {
            writer.write_sample(sample)?;
        }
        writer.finalize()?;

        let start_time = start_idx as f64 / sample_rate as f64;
        let end_time = end_idx as f64 / sample_rate as f64;
        results.push((chunk_path, start_time, end_time));

        if end_idx == samples.len() {
            break;
        }
        start_idx += step_samples;
        chunk_idx += 1;
    }

    Ok(results)
}

fn words_match(w1: &WordEntry, w1_offset: f64, w2: &WordEntry, w2_offset: f64) -> bool {
    let clean1 = w1.w.trim().trim_matches(|c: char| c.is_ascii_punctuation()).to_lowercase();
    let clean2 = w2.w.trim().trim_matches(|c: char| c.is_ascii_punctuation()).to_lowercase();
    if clean1.is_empty() || clean2.is_empty() {
        return false;
    }
    if clean1 != clean2 {
        return false;
    }
    let abs_start1 = w1_offset + w1.start;
    let abs_start2 = w2_offset + w2.start;
    (abs_start1 - abs_start2).abs() < 1.5
}

/// Stitches parsed JSON results from ASR chunks into a single transcript.
pub fn stitch_transcripts(
    chunks: &[ChunkResult],
    chunk_offsets: &[f64],
    overlap_secs: f64,
) -> Result<StitchedTranscript> {
    if chunks.is_empty() {
        return Ok(StitchedTranscript {
            text: String::new(),
            words: Vec::new(),
        });
    }

    let mut stitched_words: Vec<WordEntry> = Vec::new();

    for (k, chunk) in chunks.iter().enumerate() {
        let offset = chunk_offsets[k];
        
        if k == 0 {
            // First chunk: add all words with their absolute times
            for w in &chunk.words {
                stitched_words.push(WordEntry {
                    w: w.w.clone(),
                    start: offset + w.start,
                    end: offset + w.end,
                    conf: w.conf,
                });
            }
            continue;
        }

        // Subsequent chunks: find overlap and align
        let max_stitched_end = stitched_words.iter().map(|w| w.end).fold(0.0f64, f64::max);
        
        // Find overlapping words
        let words_a: Vec<(usize, WordEntry)> = stitched_words
            .iter()
            .enumerate()
            .filter(|(_, w)| w.start >= offset)
            .map(|(idx, w)| (idx, w.clone()))
            .collect();

        let words_b: Vec<(usize, WordEntry)> = chunk
            .words
            .iter()
            .enumerate()
            .filter(|(_, w)| offset + w.start <= max_stitched_end)
            .map(|(idx, w)| (idx, w.clone()))
            .collect();

        let mut best_match_len = 0;
        let mut best_i = 0; // index in words_a
        let mut best_j = 0; // index in words_b

        for i in 0..words_a.len() {
            for j in 0..words_b.len() {
                let mut len = 0;
                while i + len < words_a.len() && j + len < words_b.len() {
                    if words_match(&words_a[i + len].1, 0.0, &words_b[j + len].1, offset) {
                        len += 1;
                    } else {
                        break;
                    }
                }
                if len > best_match_len {
                    best_match_len = len;
                    best_i = i;
                    best_j = j;
                }
            }
        }

        let (keep_a_up_to_idx, keep_b_from_idx) = if best_match_len >= 1 {
            let mid = best_match_len / 2;
            let matched_idx_in_a = words_a[best_i + mid].0;
            let matched_idx_in_b = words_b[best_j + mid].0;
            (Some(matched_idx_in_a), matched_idx_in_b + 1)
        } else {
            (None, 0)
        };

        if let Some(cut_idx_a) = keep_a_up_to_idx {
            stitched_words.truncate(cut_idx_a + 1);
            for w in &chunk.words[keep_b_from_idx..] {
                stitched_words.push(WordEntry {
                    w: w.w.clone(),
                    start: offset + w.start,
                    end: offset + w.end,
                    conf: w.conf,
                });
            }
        } else {
            if !words_a.is_empty() && !words_b.is_empty() {
                let cut_time = offset + (overlap_secs / 2.0);
                stitched_words.retain(|w| w.start <= cut_time);
                for w in &chunk.words {
                    let abs_start = offset + w.start;
                    if abs_start > cut_time {
                        stitched_words.push(WordEntry {
                            w: w.w.clone(),
                            start: abs_start,
                            end: offset + w.end,
                            conf: w.conf,
                        });
                    }
                }
            } else {
                for w in &chunk.words {
                    stitched_words.push(WordEntry {
                        w: w.w.clone(),
                        start: offset + w.start,
                        end: offset + w.end,
                        conf: w.conf,
                    });
                }
            }
        }
    }

    // Reconstruct the text transcript
    let mut words_text = Vec::new();
    for w in &stitched_words {
        words_text.push(w.w.clone());
    }
    
    // Stitch text words with spaces, handle basic spacing/punctuation
    let mut text = String::new();
    for (i, w) in words_text.iter().enumerate() {
        if i > 0 {
            // If word is punctuation, don't prepend space
            let first_char = w.chars().next().unwrap_or(' ');
            if first_char.is_ascii_punctuation() {
                text.push_str(w);
            } else {
                text.push(' ');
                text.push_str(w);
            }
        } else {
            text.push_str(w);
        }
    }

    Ok(StitchedTranscript {
        text,
        words: stitched_words,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_words_matching_logic() {
        let w1 = WordEntry { w: "Hello,".to_string(), start: 0.1, end: 0.5, conf: 0.9 };
        let w2 = WordEntry { w: "hello".to_string(), start: 10.1, end: 10.5, conf: 0.8 };

        // Match with absolute offset
        assert!(words_match(&w1, 10.0, &w2, 0.0));
        assert!(words_match(&w1, 0.0, &w2, -10.0));

        // Different word text should not match
        let w3 = WordEntry { w: "world".to_string(), start: 0.1, end: 0.5, conf: 0.9 };
        assert!(!words_match(&w1, 0.0, &w3, 0.0));

        // Same word text but too far apart should not match
        assert!(!words_match(&w1, 8.0, &w2, 0.0)); // 2.1s difference
    }

    #[test]
    fn test_stitch_transcripts_perfect_overlap() {
        let chunk1 = ChunkResult {
            text: "we are meeting about project".to_string(),
            words: vec![
                WordEntry { w: "we".to_string(), start: 0.0, end: 0.3, conf: 1.0 },
                WordEntry { w: "are".to_string(), start: 0.4, end: 0.7, conf: 1.0 },
                WordEntry { w: "meeting".to_string(), start: 0.8, end: 1.3, conf: 1.0 },
                WordEntry { w: "about".to_string(), start: 1.4, end: 1.8, conf: 1.0 },
                WordEntry { w: "project".to_string(), start: 1.9, end: 2.4, conf: 1.0 },
            ],
        };

        let chunk2 = ChunkResult {
            text: "meeting about project mind cap".to_string(),
            words: vec![
                WordEntry { w: "meeting".to_string(), start: 0.0, end: 0.5, conf: 1.0 },
                WordEntry { w: "about".to_string(), start: 0.6, end: 1.0, conf: 1.0 },
                WordEntry { w: "project".to_string(), start: 1.1, end: 1.6, conf: 1.0 },
                WordEntry { w: "mind".to_string(), start: 1.7, end: 2.1, conf: 1.0 },
                WordEntry { w: "cap".to_string(), start: 2.2, end: 2.6, conf: 1.0 },
            ],
        };

        // chunk2 starts at offset 0.8 (where "meeting" starts in chunk1)
        let stitched = stitch_transcripts(&[chunk1, chunk2], &[0.0, 0.8], 1.6).unwrap();

        assert_eq!(stitched.text, "we are meeting about project mind cap");
        assert_eq!(stitched.words.len(), 7);
        assert_eq!(stitched.words[0].w, "we");
        assert_eq!(stitched.words[2].w, "meeting");
        assert_eq!(stitched.words[4].w, "project");
        assert_eq!(stitched.words[5].w, "mind");
        assert_eq!(stitched.words[6].w, "cap");
    }

    #[test]
    fn test_stitch_transcripts_no_overlap_fallback() {
        let chunk1 = ChunkResult {
            text: "first segment".to_string(),
            words: vec![
                WordEntry { w: "first".to_string(), start: 0.0, end: 0.5, conf: 1.0 },
                WordEntry { w: "segment".to_string(), start: 0.6, end: 1.2, conf: 1.0 },
            ],
        };

        let chunk2 = ChunkResult {
            text: "second segment".to_string(),
            words: vec![
                WordEntry { w: "second".to_string(), start: 0.0, end: 0.5, conf: 1.0 },
                WordEntry { w: "segment".to_string(), start: 0.6, end: 1.2, conf: 1.0 },
            ],
        };

        // Offset is 2.0. Midpoint fallback will cut at 2.0 + 0.5 = 2.5
        let stitched = stitch_transcripts(&[chunk1, chunk2], &[0.0, 2.0], 1.0).unwrap();

        assert_eq!(stitched.text, "first segment second segment");
        assert_eq!(stitched.words.len(), 4);
    }
}

