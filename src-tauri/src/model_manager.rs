use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelType {
    InferenceMultimodal, // Gemma 4 E4B
    InferenceLanguage,   // Llama/Qwen
    Unknown,
}

#[derive(Debug, Clone)]
pub struct ModelRegistry {
    pub path: PathBuf,
    pub model_type: ModelType,
    pub size_bytes: u64,
}

pub struct ModelManager {
    models: HashMap<String, ModelRegistry>,
}

impl Default for ModelManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelManager {
    pub fn new() -> Self {
        Self {
            models: HashMap::new(),
        }
    }

    pub fn scan_models_dir(&mut self, app_data: &Path) {
        let models_dir = app_data.join("models");
        if !models_dir.exists() {
            return;
        }

        if let Ok(entries) = std::fs::read_dir(models_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(ext) = path.extension() {
                        if ext == "gguf" || ext == "bin" {
                            let filename = path.file_name().unwrap().to_string_lossy().to_string();
                            let metadata = entry.metadata().unwrap();
                            let model_type = Self::infer_model_type(&filename);

                            self.models.insert(
                                filename,
                                ModelRegistry {
                                    path,
                                    model_type,
                                    size_bytes: metadata.len(),
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    fn infer_model_type(filename: &str) -> ModelType {
        if filename.to_lowercase().contains("gemma") {
            ModelType::InferenceMultimodal
        } else if filename.ends_with(".gguf") {
            ModelType::InferenceLanguage
        } else {
            ModelType::Unknown
        }
    }

    pub fn get_model(&self, filename: &str) -> Option<&ModelRegistry> {
        self.models.get(filename)
    }

    pub fn get_multimodal_model(&self) -> Option<&ModelRegistry> {
        self.models
            .values()
            .find(|m| m.model_type == ModelType::InferenceMultimodal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gemma_fallback_type_inference() {
        assert_eq!(
            ModelManager::infer_model_type("gemma4:e2b"),
            ModelType::InferenceMultimodal,
            "Gemma 4 must be tagged as multimodal"
        );
        assert_eq!(
            ModelManager::infer_model_type("gemma-2b-it-q4_k_m.gguf"),
            ModelType::InferenceMultimodal,
            "Any Gemma model must be tagged as multimodal"
        );
        assert_eq!(
            ModelManager::infer_model_type("Qwen2.5-1.5B.gguf"),
            ModelType::InferenceLanguage,
            "Non-gemma gguf should be language model"
        );
    }
}
