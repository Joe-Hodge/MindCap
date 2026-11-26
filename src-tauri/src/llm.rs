use crate::AppState;
use anyhow::{anyhow, Result};
#[cfg(feature = "local-llm")]
use llama_cpp_2::context::params::LlamaContextParams;
#[cfg(feature = "local-llm")]
use llama_cpp_2::llama_backend::LlamaBackend;
#[cfg(feature = "local-llm")]
use llama_cpp_2::llama_batch::LlamaBatch;
#[cfg(feature = "local-llm")]
use llama_cpp_2::model::params::LlamaModelParams;
#[cfg(feature = "local-llm")]
use llama_cpp_2::model::LlamaModel;
#[cfg(feature = "local-llm")]
use llama_cpp_2::sampling::LlamaSampler;
use serde::Serialize;
use std::path::{Path, PathBuf};
#[cfg(feature = "local-llm")]
use std::sync::Arc;

pub const DEFAULT_MODEL_FILENAME: &str = "gemma-4-E4B-it-Q4_K_M.gguf";
const DEFAULT_CONTEXT_TOKENS: usize = 32768;
const MIN_CONTEXT_TOKENS: usize = 512;
const DEFAULT_UBATCH_TOKENS: u32 = 512;

fn bounded_context_tokens(requested: u32) -> usize {
    (requested as usize).clamp(MIN_CONTEXT_TOKENS, DEFAULT_CONTEXT_TOKENS)
}

// --- Thinking Channel Tag Stripping -----------------------------------------
//
// Gemma 4 models emit multimodal channel control tokens at the start of
// every response when decoded via llama.cpp:
//   <|channel>thought\n<channel|>...actual content...
//
// These are internal routing markers, not user-facing text.  We strip them
// so callers always receive clean output.

/// Opening tag for the thinking channel (Gemma 4 family).
const CHANNEL_OPEN: &str = "<|channel>";
/// Closing tag for the thinking channel (Gemma 4 family).
const CHANNEL_CLOSE: &str = "<channel|>";

/// Strip Gemma 4 thinking-channel tags from model output.
///
/// Handles multiple patterns observed in the wild:
/// - `<|channel>thought\n<channel|>content` → `content`
/// - `<|channel>thought<channel|>content`     → `content`  (no newline)
/// - Multiple `<|channel>...<channel|>` pairs  → all stripped
/// - Standalone `<channel|>` without opener    → stripped
pub fn strip_thinking_channel_tags(text: &str) -> String {
    let mut result = text.to_string();

    // Strip all <|channel>...<channel|> pairs (greedy per-pair, handles nesting)
    loop {
        let Some(open_start) = result.find(CHANNEL_OPEN) else {
            break;
        };
        let search_from = open_start + CHANNEL_OPEN.len();
        if let Some(close_rel) = result[search_from..].find(CHANNEL_CLOSE) {
            let close_end = search_from + close_rel + CHANNEL_CLOSE.len();
            result.replace_range(open_start..close_end, "");
        } else {
            // Opener without closer — strip to end of first line (the "thought" label)
            let eol = result[search_from..]
                .find('\n')
                .map(|p| search_from + p + 1)
                .unwrap_or(result.len());
            result.replace_range(open_start..eol, "");
            break;
        }
    }

    // Strip any orphaned <channel|> markers (can appear after partial generation)
    result = result.replace(CHANNEL_CLOSE, "");

    result.trim().to_string()
}

fn prompt_batch_capacity(prompt_tokens: usize, context_tokens: usize) -> Result<usize> {
    if prompt_tokens >= context_tokens {
        return Err(anyhow!(
            "Prompt is {} tokens, exceeding {} token context limit",
            prompt_tokens,
            context_tokens
        ));
    }

    Ok((prompt_tokens + 1).max(DEFAULT_UBATCH_TOKENS as usize))
}

// --- Chat Template Engine ---------------------------------------------------
//
// Every instruction-tuned model expects a specific prompt format.
// Sending the wrong format produces garbage.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChatTemplate {
    /// Qwen, Yi, Hermes, OpenHermes, Dolphin, NousResearch
    ChatML,
    /// Google Gemma 2/4
    Gemma,
    /// Meta Llama 3.x / 4 Scout
    Llama3,
    /// Microsoft Phi-3/4
    Phi,
    /// Mistral / Ministral
    Mistral,
}

impl ChatTemplate {
    /// Format a system+user pair into the model's expected prompt structure.
    /// Returns a string ending with the assistant turn opening.
    pub fn format(&self, system: &str, user: &str) -> String {
        match self {
            Self::ChatML => [
                "<|im_start|>system\n",
                system,
                "<|im_end|>\n",
                "<|im_start|>user\n",
                user,
                "<|im_end|>\n",
                "<|im_start|>assistant\n",
            ]
            .concat(),
            Self::Gemma => [
                "<start_of_turn>user\n",
                system,
                "\n\n",
                user,
                "<end_of_turn>\n<start_of_turn>model\n",
            ]
            .concat(),
            Self::Llama3 => [
                "<|begin_of_text|><|start_header_id|>system<|end_header_id|>\n\n",
                system,
                "<|eot_id|><|start_header_id|>user<|end_header_id|>\n\n",
                user,
                "<|eot_id|><|start_header_id|>assistant<|end_header_id|>\n\n",
            ]
            .concat(),
            Self::Phi => [
                "<|system|>\n",
                system,
                "<|end|>\n",
                "<|user|>\n",
                user,
                "<|end|>\n",
                "<|assistant|>\n",
            ]
            .concat(),
            Self::Mistral => ["[INST] ", system, "\n\n", user, " [/INST]"].concat(),
        }
    }

    /// Detect the template family from a GGUF filename.
    pub fn detect_from_filename(filename: &str) -> Self {
        let f = filename.to_lowercase();
        if f.contains("qwen")
            || f.contains("yi-")
            || f.contains("hermes")
            || f.contains("dolphin")
            || f.contains("nous")
            || f.contains("openchat")
        {
            Self::ChatML
        } else if f.contains("gemma") {
            Self::Gemma
        } else if f.contains("llama") || f.contains("scout") {
            Self::Llama3
        } else if f.contains("phi") {
            Self::Phi
        } else if f.contains("mistral") || f.contains("ministral") || f.contains("mixtral") {
            Self::Mistral
        } else {
            log::warn!(
                "Unknown model family for '{}', defaulting to ChatML",
                filename
            );
            Self::ChatML
        }
    }
}

// --- Shared Model Handle ----------------------------------------------------

/// Holds the backend singleton and the loaded model.
/// Stored behind `Arc` in `AppState` so the model survives across inference calls.
pub struct LlamaShared {
    #[cfg(feature = "local-llm")]
    pub backend: Arc<LlamaBackend>,
    #[cfg(feature = "local-llm")]
    pub model: LlamaModel,
    pub model_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ActiveLlmStatus {
    pub filename: String,
    pub display_name: String,
    pub path: String,
    pub configured_filename: String,
    pub loaded_filename: Option<String>,
    pub is_loaded: bool,
    pub exists: bool,
    pub storage: String,
    pub execution: String,
}

// --- LLM Engine (public API surface) ----------------------------------------

pub struct LlmEngine;

impl LlmEngine {
    /// Load the model into AppState if not already loaded.
    /// All layers are offloaded to GPU via `with_n_gpu_layers(999)`.
    #[cfg(feature = "local-llm")]
    pub async fn ensure_loaded(state: &AppState, app_data: &Path, _temperature: f32) -> Result<()> {
        let mut model_lock = state.llm_model.lock().await;
        let desired_model_path = Self::default_model_path(app_data);
        let model_is_current = model_lock
            .as_ref()
            .map(|shared| shared.model_path == desired_model_path)
            .unwrap_or(false);

        if !model_is_current {
            let model_path = desired_model_path;
            log::info!(
                "Loading LLM model from {:?} (llama-cpp-2, CUDA)",
                model_path
            );

            if !model_path.exists() {
                return Err(anyhow!(
                    "Model file not found: {:?}. Download a .gguf model to the models/ directory.",
                    model_path
                ));
            }

            let load_result = tokio::task::spawn_blocking(move || -> Result<LlamaShared> {
                let backend = LlamaBackend::init()
                    .map_err(|e| anyhow!("Failed to init llama backend: {}", e))?;
                let backend = Arc::new(backend);

                // Offload ALL layers to GPU. 999 is a safe "all layers" value.
                let model_params = LlamaModelParams::default().with_n_gpu_layers(999);

                log::info!("Loading model with n_gpu_layers=999 (full GPU offload)...");
                let model = LlamaModel::load_from_file(&backend, &model_path, &model_params)
                    .map_err(|e| anyhow!("Failed to load model {:?}: {}", model_path, e))?;

                log::info!(
                    "Model loaded: {} params, {} layers, vocab={}",
                    model.n_params(),
                    model.n_layer(),
                    model.n_vocab()
                );

                Ok(LlamaShared {
                    backend,
                    model,
                    model_path,
                })
            })
            .await;

            match load_result {
                Ok(Ok(shared)) => {
                    log::info!("LLM loaded successfully via llama-cpp-2 (CUDA)");
                    *model_lock = Some(Arc::new(shared));
                }
                Ok(Err(e)) => return Err(e),
                Err(e) => return Err(anyhow!("Model loading task panicked: {}", e)),
            }
        }
        Ok(())
    }

    #[cfg(not(feature = "local-llm"))]
    pub async fn ensure_loaded(
        _state: &AppState,
        _app_data: &Path,
        _temperature: f32,
    ) -> Result<()> {
        Err(anyhow!(
            "Local LLM support is disabled for this build. Rebuild with the `local-llm` feature."
        ))
    }

    /// Resolve the active model filename to a template family.
    #[cfg(feature = "local-llm")]
    fn active_template(app_data: &Path) -> ChatTemplate {
        let model_path = Self::default_model_path(app_data);
        let filename = model_path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        ChatTemplate::detect_from_filename(&filename)
    }

    /// Run a full completion: tokenize, decode prompt, generate tokens, stream them.
    #[allow(clippy::too_many_arguments)]
    #[cfg(feature = "local-llm")]
    pub async fn complete(
        state: &AppState,
        _model_path: &Path,
        system_prompt: &str,
        user_prompt: &str,
        temperature: f32,
        max_context: u32,
        _lora_path: Option<&Path>,
        tx: Option<tokio::sync::mpsc::Sender<String>>,
    ) -> Result<String> {
        let _lock = crate::scheduler::GpuScheduler::start_llm().await?;
        let app_data = crate::storage::app_data_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self::ensure_loaded(state, &app_data, temperature).await?;

        let model_lock = state.llm_model.lock().await;
        let shared = model_lock.as_ref().unwrap().clone();
        drop(model_lock);

        // Format prompt using the correct chat template for the active model
        let template = Self::active_template(&app_data);
        let full_prompt = template.format(system_prompt, user_prompt);
        log::info!(
            "Starting inference (template: {:?}, temp: {})...",
            template,
            temperature
        );
        let context_tokens = bounded_context_tokens(max_context);

        let (resp_tx, mut resp_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let temp = temperature;

        let spawn_res = tokio::task::spawn_blocking(move || -> Result<String> {
            // --- Create context ---
            let ctx_params = LlamaContextParams::default()
                .with_n_ctx(Some(
                    std::num::NonZeroU32::new(context_tokens as u32).unwrap(),
                ))
                .with_n_batch(context_tokens as u32)
                .with_n_ubatch(DEFAULT_UBATCH_TOKENS);
            let mut ctx = shared
                .model
                .new_context(&shared.backend, ctx_params)
                .map_err(|e| anyhow!("Failed to create context: {}", e))?;

            // --- Tokenize prompt ---
            let tokens_list = shared
                .model
                .str_to_token(&full_prompt, llama_cpp_2::model::AddBos::Always)
                .map_err(|e| anyhow!("Tokenization failed: {}", e))?;

            log::info!("Prompt tokenized: {} tokens", tokens_list.len());

            let batch_size = prompt_batch_capacity(tokens_list.len(), context_tokens)?;

            // --- Feed prompt into batch ---
            // `LlamaBatch` and `n_batch` must both fit the prompt. If the
            // context batch is smaller, llama.cpp aborts the whole process.
            let mut batch = LlamaBatch::new(batch_size, 1);

            for (i, &token) in tokens_list.iter().enumerate() {
                let is_last = i == tokens_list.len() - 1;
                batch
                    .add(token, i as i32, &[0], is_last)
                    .map_err(|e| anyhow!("Failed to add token {} to batch: {}", i, e))?;
            }

            ctx.decode(&mut batch)
                .map_err(|e| anyhow!("Failed to decode prompt batch: {}", e))?;

            // --- Generation loop with stateful UTF-8 decoder ---
            let mut decoder = encoding_rs::UTF_8.new_decoder();
            let mut final_response = String::new();
            let mut n_cur = batch.n_tokens();
            let max_gen_tokens = 2048;

            for _ in 0..max_gen_tokens {
                // Get logits for the last token
                let mut candidates = ctx.token_data_array_ith(batch.n_tokens() - 1);

                // Sample: greedy if temp near zero, otherwise use temperature + dist
                let new_token_id = if temp < 0.05 {
                    candidates.sample_token_greedy()
                } else {
                    let temp_sampler = LlamaSampler::temp(temp);
                    candidates.apply_sampler(&temp_sampler);
                    candidates.sample_token(42)
                };

                if shared.model.is_eog_token(new_token_id) {
                    break;
                }

                // --- Decode token to string using stateful decoder ---
                let piece = shared
                    .model
                    .token_to_piece(new_token_id, &mut decoder, false, None)
                    .map_err(|e| anyhow!("token_to_piece failed: {}", e))?;

                if !piece.is_empty() {
                    final_response.push_str(&piece);
                    let _ = resp_tx.send(piece);
                }

                // Feed the new token back
                batch.clear();
                batch
                    .add(new_token_id, n_cur, &[0], true)
                    .map_err(|e| anyhow!("Batch add failed at pos {}: {}", n_cur, e))?;
                n_cur += 1;

                ctx.decode(&mut batch)
                    .map_err(|e| anyhow!("Decode failed at step {}: {}", n_cur, e))?;
            }

            Ok(final_response)
        });

        // Relay chunks from the blocking thread to the caller's streaming channel.
        // We buffer the first ~100 chars to detect and strip thinking-channel tags
        // before any text reaches the UI.
        let mut final_response = String::new();
        let mut stream_buffer = String::new();
        let mut prefix_stripped = false;
        const CHANNEL_DETECT_LIMIT: usize = 100;

        while let Some(chunk) = resp_rx.recv().await {
            final_response.push_str(&chunk);

            if let Some(ref sender) = tx {
                if !prefix_stripped {
                    stream_buffer.push_str(&chunk);
                    // Once we've buffered enough to detect the full tag pair,
                    // strip and flush.
                    if stream_buffer.len() >= CHANNEL_DETECT_LIMIT
                        || stream_buffer.contains(CHANNEL_CLOSE)
                    {
                        let clean = strip_thinking_channel_tags(&stream_buffer);
                        if !clean.is_empty() {
                            let _ = sender.send(clean).await;
                        }
                        prefix_stripped = true;
                        stream_buffer.clear();
                    }
                } else {
                    // After prefix is handled, relay chunks directly
                    let _ = sender.send(chunk).await;
                }
            }
        }

        // Flush any remaining buffered text that never hit the detection limit
        if !prefix_stripped && !stream_buffer.is_empty() {
            if let Some(ref sender) = tx {
                let clean = strip_thinking_channel_tags(&stream_buffer);
                if !clean.is_empty() {
                    let _ = sender.send(clean).await;
                }
            }
        }

        // Await the blocking task to propagate panics/errors
        let inner_res = spawn_res
            .await
            .map_err(|e| anyhow!("Inference task panicked: {}", e))?;

        let final_response = match inner_res {
            Ok(resp) => resp,
            Err(e) => return Err(e),
        };

        // Strip thinking channel tags from the final assembled response
        let res = strip_thinking_channel_tags(&final_response);
        if res.is_empty() {
            return Err(anyhow!("LLM produced empty output."));
        }
        Ok(res)
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg(not(feature = "local-llm"))]
    pub async fn complete(
        _state: &AppState,
        _model_path: &Path,
        _system_prompt: &str,
        _user_prompt: &str,
        _temperature: f32,
        _max_context: u32,
        _lora_path: Option<&Path>,
        _tx: Option<tokio::sync::mpsc::Sender<String>>,
    ) -> Result<String> {
        Err(anyhow!(
            "Local LLM support is disabled for this build. Rebuild with the `local-llm` feature."
        ))
    }

    /// Resolve the path to the default base model (Gemma E4B), ignoring any user-selected models.
    pub fn base_model_path(app_data: &Path) -> PathBuf {
        crate::storage::models_dir(app_data).join(crate::model_registry::default_model_filename())
    }

    /// Resolve which .gguf model file to load based on config.json.
    pub fn default_model_path(app_data: &Path) -> PathBuf {
        let config_path = app_data.join("config.json");
        let mut model_filename = crate::model_registry::default_model_filename();

        if config_path.exists() {
            if let Ok(config_str) = std::fs::read_to_string(&config_path) {
                if let Ok(config_json) = serde_json::from_str::<serde_json::Value>(&config_str) {
                    if let Some(local_model) = config_json
                        .get("llm")
                        .and_then(|m| m.get("local_model"))
                        .and_then(|m| m.as_str())
                    {
                        if !local_model.trim().is_empty() {
                            model_filename = local_model.to_string();
                        }
                    } else if let Some(tier) = config_json
                        .get("ai_model")
                        .and_then(|m| m.get("tier"))
                        .and_then(|t| t.as_str())
                    {
                        model_filename = match tier {
                            "standard" => "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf".to_string(),
                            "advanced" => DEFAULT_MODEL_FILENAME.to_string(),
                            "frontier" => DEFAULT_MODEL_FILENAME.to_string(),
                            "premium" => DEFAULT_MODEL_FILENAME.to_string(),
                            _ => DEFAULT_MODEL_FILENAME.to_string(),
                        };
                    }
                }
            }
        }

        crate::storage::models_dir(app_data).join(model_filename)
    }

    /// Use the LLM to map generic "Speaker N" labels to real names from transcript context.
    pub async fn discover_speaker_mapping(
        state: &AppState,
        app_data: &Path,
        raw_transcript: &str,
    ) -> anyhow::Result<std::collections::HashMap<String, String>> {
        let model_path = Self::default_model_path(app_data);

        // Load GBNF grammar if available for structured JSON output
        let grammar_path = crate::storage::app_data_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("models")
            .join("grammars")
            .join("speaker_mapping.gbnf");

        let grammar_text = std::fs::read_to_string(&grammar_path).unwrap_or_default();

        let system_prompt = if grammar_text.is_empty() {
            "You are an AI stenographer. Carefully analyze the given transcript specifically to identify who is speaking. \
Find statements like 'I am [Name]' or 'with me, [Name]' or context clues that reveal a generic Speaker ID's true identity. \
Return ONLY a raw JSON dictionary mapping the EXACT generic IDs (e.g. 'Speaker 1', 'Speaker 2') to their deduced names. \
If you can deduce a name, include it. Return an empty dictionary `{}` ONLY if absolutely no names can be deduced. \
Do not output markdown code blocks. Just output raw JSON format. \
Example: {\"Speaker 2\": \"Rory Stewart\", \"Speaker 3\": \"Alistair Campbell\"}".to_string()
        } else {
            format!(
                "You are an AI stenographer. Carefully analyze the given transcript specifically to identify who is speaking. \
Find statements like 'I am [Name]' or 'with me, [Name]' or context clues that reveal a generic Speaker ID's true identity. \
Return ONLY a raw JSON dictionary mapping the EXACT generic IDs (e.g. 'Speaker 1', 'Speaker 2') to their deduced names. \
If you can deduce a name, include it. Return an empty dictionary `{{}}` ONLY if absolutely no names can be deduced. \
Do not output markdown code blocks. Just output raw JSON format. \
Example: {{\"Speaker 2\": \"Rory Stewart\", \"Speaker 3\": \"Alistair Campbell\"}}\n\nStrictly adhere to this GBNF syntax:\n{}",
                grammar_text
            )
        };

        let result = Self::complete(
            state,
            &model_path,
            &system_prompt,
            raw_transcript,
            0.1,
            4096,
            None,
            None,
        )
        .await;

        match result {
            Ok(json_str) => {
                let cleaned = json_str
                    .trim()
                    .trim_start_matches("```json")
                    .trim_start_matches("```")
                    .trim_end_matches("```")
                    .trim();
                let parsed: std::collections::HashMap<String, String> =
                    match serde_json::from_str(cleaned) {
                        Ok(map) => map,
                        Err(e) => {
                            log::warn!(
                                "SLM returned invalid JSON for speaker mapping: {}, string was: {}",
                                e,
                                cleaned
                            );
                            std::collections::HashMap::new()
                        }
                    };
                Ok(parsed)
            }
            Err(e) => Err(e),
        }
    }
}

pub fn lenses_dir(app_data: &Path) -> PathBuf {
    app_data.join("models").join("lenses")
}

pub fn active_model_status(app_data: &Path, loaded_model_path: Option<&Path>) -> ActiveLlmStatus {
    let configured_path = LlmEngine::default_model_path(app_data);
    let active_path = loaded_model_path.unwrap_or(&configured_path);
    let filename = active_path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let configured_filename = configured_path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let loaded_filename = loaded_model_path.and_then(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
    });

    ActiveLlmStatus {
        display_name: display_model_name(&filename),
        filename,
        path: active_path.to_string_lossy().to_string(),
        configured_filename,
        loaded_filename,
        is_loaded: loaded_model_path.is_some(),
        exists: active_path.exists(),
        storage: "Local".to_string(),
        execution: "On-device".to_string(),
    }
}

pub fn display_model_name(filename: &str) -> String {
    if let Some(registered) = crate::model_registry::approved_model_registry()
        .models
        .into_iter()
        .find(|model| model.filename.eq_ignore_ascii_case(filename))
    {
        return registered.display_name;
    }

    let stem = filename
        .strip_suffix(".gguf")
        .or_else(|| filename.strip_suffix(".GGUF"))
        .unwrap_or(filename);
    let lower = stem.to_lowercase();

    if lower.contains("gemma-4") && lower.contains("e4b") {
        return "Gemma 4 E4B IT Q4_K_M".to_string();
    }
    if lower.contains("ministral-3-3b") {
        return "Ministral 3 3B Instruct Q4_K_M".to_string();
    }
    if lower.contains("qwen3.5") && lower.contains("4b") {
        return "Qwen 3.5 4B Q4_K_M".to_string();
    }
    if lower.contains("qwen3.5") && lower.contains("2b") {
        return "Qwen 3.5 2B Q4_K_M".to_string();
    }
    if lower.contains("qwen3") && lower.contains("4b") {
        return "Qwen3 4B Q4_K_M".to_string();
    }
    if lower.contains("llama") {
        return stem.replace(['-', '_'], " ");
    }

    stem.replace(['-', '_'], " ")
}

// --- Unit Tests -------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_model_mapping_resolves_to_gemma() {
        let mock_path = Path::new("mock_data_dir");
        let model_path = LlmEngine::default_model_path(mock_path);
        assert_eq!(
            model_path.file_name().unwrap().to_str().unwrap(),
            "gemma-4-E4B-it-Q4_K_M.gguf",
            "Default should resolve to Gemma 4 E4B model"
        );
    }

    #[test]
    fn test_chatml_template_format() {
        let prompt = ChatTemplate::ChatML.format("You are helpful.", "Hello!");
        assert!(prompt.contains("system"));
        assert!(prompt.contains("You are helpful."));
        assert!(prompt.contains("user"));
        assert!(prompt.contains("Hello!"));
        assert!(prompt.contains("assistant"));
    }

    #[test]
    fn test_template_detection_qwen() {
        assert_eq!(
            ChatTemplate::detect_from_filename("Qwen3.5-4B-Instruct-Q4_K_M.gguf"),
            ChatTemplate::ChatML
        );
    }

    #[test]
    fn test_template_detection_gemma() {
        assert_eq!(
            ChatTemplate::detect_from_filename("gemma-4-e4b-it-Q4_K_M.gguf"),
            ChatTemplate::Gemma
        );
    }

    #[test]
    fn test_template_detection_llama() {
        assert_eq!(
            ChatTemplate::detect_from_filename("Meta-Llama-3.1-8B-Instruct-Q4_K_M.gguf"),
            ChatTemplate::Llama3
        );
    }

    #[test]
    fn test_template_detection_phi() {
        assert_eq!(
            ChatTemplate::detect_from_filename("phi-4-mini-instruct.Q4_K_M.gguf"),
            ChatTemplate::Phi
        );
    }

    #[test]
    fn test_template_detection_mistral() {
        assert_eq!(
            ChatTemplate::detect_from_filename("Mistral-7B-Instruct-v0.3-Q4_K_M.gguf"),
            ChatTemplate::Mistral
        );
    }

    #[test]
    fn test_template_detection_unknown_defaults_to_chatml() {
        assert_eq!(
            ChatTemplate::detect_from_filename("some-random-model.gguf"),
            ChatTemplate::ChatML
        );
    }

    #[test]
    fn test_prompt_batch_capacity_allows_long_prompt_under_context() {
        assert_eq!(prompt_batch_capacity(2852, 4096).unwrap(), 2853);
    }

    #[test]
    fn test_prompt_batch_capacity_rejects_prompt_at_context_limit() {
        let err = prompt_batch_capacity(4096, 4096).unwrap_err().to_string();
        assert!(err.contains("exceeding 4096 token context limit"));
    }

    #[test]
    fn test_bounded_context_tokens_clamps_to_supported_range() {
        assert_eq!(bounded_context_tokens(256), 512);
        assert_eq!(bounded_context_tokens(2048), 2048);
        assert_eq!(bounded_context_tokens(40000), 32768);
    }

    #[test]
    fn test_default_without_config_stays_on_gemma_target() {
        let mock_path = Path::new("mock_data_dir");
        let model_path = LlmEngine::default_model_path(mock_path);
        let filename = model_path.file_name().unwrap().to_str().unwrap();
        assert_eq!(filename, DEFAULT_MODEL_FILENAME);
    }

    #[test]
    fn test_default_model_filename_matches_approved_registry() {
        let approved_default = crate::model_registry::approved_model_by_role("default")
            .expect("default model must be present in approved registry");

        assert_eq!(approved_default.filename, DEFAULT_MODEL_FILENAME);
        assert_eq!(approved_default.status, "default_candidate");
        assert!(!approved_default.evidence.llm_benchmark_result.is_empty());
    }

    #[test]
    fn test_gemma_local_model_config_is_respected() {
        let temp_dir = tempfile::tempdir().unwrap();
        let config_path = temp_dir.path().join("config.json");
        std::fs::write(
            &config_path,
            r#"{"llm":{"local_model":"gemma-4-e4b-it-Q4_K_M.gguf"}}"#,
        )
        .unwrap();

        let model_path = LlmEngine::default_model_path(temp_dir.path());

        assert_eq!(
            model_path.file_name().unwrap().to_str().unwrap(),
            "gemma-4-e4b-it-Q4_K_M.gguf"
        );
    }

    #[test]
    fn test_display_model_name_identifies_gemma() {
        assert_eq!(
            display_model_name("gemma-4-E4B-it-Q4_K_M.gguf"),
            "Gemma 4 E4B IT"
        );
    }

    // --- Thinking Channel Tag Stripping Tests --------------------------------

    #[test]
    fn strip_thinking_channel_tags_removes_standard_prefix() {
        let input = "<|channel>thought\n<channel|>## Executive Summary\nMarkets fell.";
        assert_eq!(
            strip_thinking_channel_tags(input),
            "## Executive Summary\nMarkets fell."
        );
    }

    #[test]
    fn strip_thinking_channel_tags_removes_prefix_without_newline() {
        let input = "<|channel>thought<channel|>## Summary\nDone.";
        assert_eq!(
            strip_thinking_channel_tags(input),
            "## Summary\nDone."
        );
    }

    #[test]
    fn strip_thinking_channel_tags_removes_multiple_pairs() {
        let input = "<|channel>thought\n<channel|>First block <|channel>inner<channel|>clean text";
        assert_eq!(
            strip_thinking_channel_tags(input),
            "First block clean text"
        );
    }

    #[test]
    fn strip_thinking_channel_tags_removes_orphaned_close_tag() {
        let input = "<channel|>## Executive Summary\nClean content.";
        assert_eq!(
            strip_thinking_channel_tags(input),
            "## Executive Summary\nClean content."
        );
    }

    #[test]
    fn strip_thinking_channel_tags_preserves_clean_text() {
        let input = "## Executive Summary\nNo channel tags here.";
        assert_eq!(
            strip_thinking_channel_tags(input),
            "## Executive Summary\nNo channel tags here."
        );
    }

    #[test]
    fn strip_thinking_channel_tags_handles_json_with_prefix() {
        let input = r#"<|channel>thought
<channel|>{"actions": [{"owner": "Alice", "task": "Send report"}]}"#;
        let stripped = strip_thinking_channel_tags(input);
        assert!(stripped.starts_with('{'));
        let parsed: serde_json::Value = serde_json::from_str(&stripped).unwrap();
        assert!(parsed.get("actions").is_some());
    }

    #[test]
    fn strip_thinking_channel_tags_handles_unclosed_opener() {
        let input = "<|channel>thought\nSome orphaned content without close tag";
        let stripped = strip_thinking_channel_tags(input);
        assert!(!stripped.contains("<|channel>"));
        assert!(
            stripped.contains("Some orphaned content") || stripped.is_empty(),
            "should handle unclosed opener gracefully"
        );
    }

    #[test]
    fn strip_thinking_channel_tags_handles_empty_string() {
        assert_eq!(strip_thinking_channel_tags(""), "");
    }

    #[test]
    fn strip_thinking_channel_tags_handles_whitespace_only() {
        assert_eq!(strip_thinking_channel_tags("  \n  "), "");
    }

    // --- End Thinking Channel Tag Tests --------------------------------------

    #[test]
    fn test_resolved_model_status_uses_configured_model_filename() {
        let temp_dir = tempfile::tempdir().unwrap();
        let config_path = temp_dir.path().join("config.json");
        std::fs::create_dir_all(temp_dir.path().join("models")).unwrap();
        std::fs::write(
            &config_path,
            r#"{"llm":{"local_model":"gemma-4-E4B-it-Q4_K_M.gguf"}}"#,
        )
        .unwrap();

        let status = active_model_status(temp_dir.path(), None);

        assert_eq!(status.filename, "gemma-4-E4B-it-Q4_K_M.gguf");
        assert_eq!(status.display_name, "Gemma 4 E4B IT");
        assert_eq!(status.storage, "Local");
        assert_eq!(status.execution, "On-device");
    }

    #[test]
    fn test_resolved_model_status_reports_loaded_model_when_available() {
        let temp_dir = tempfile::tempdir().unwrap();
        let config_path = temp_dir.path().join("config.json");
        std::fs::create_dir_all(temp_dir.path().join("models")).unwrap();
        std::fs::write(
            &config_path,
            r#"{"llm":{"local_model":"gemma-4-E4B-it-Q4_K_M.gguf"}}"#,
        )
        .unwrap();
        let loaded_path = temp_dir
            .path()
            .join("models")
            .join("Ministral-3-3B-Instruct-2512-Q4_K_M.gguf");

        let status = active_model_status(temp_dir.path(), Some(&loaded_path));

        assert_eq!(status.filename, "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf");
        assert_eq!(status.configured_filename, "gemma-4-E4B-it-Q4_K_M.gguf");
        assert_eq!(
            status.loaded_filename,
            Some("Ministral-3-3B-Instruct-2512-Q4_K_M.gguf".to_string())
        );
        assert!(status.is_loaded);
    }
}
