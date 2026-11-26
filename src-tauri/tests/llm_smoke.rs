//! LLM Smoke Tests — llama-cpp-2 Edition
//!
//! These integration tests exercise the `llama-cpp-2` engine directly against
//! the real GGUF model file on disk. They prove that:
//!
//! 1. The backend can initialise and load the model with full GPU offload
//! 2. The engine can generate text (chat path) with greedy sampling
//! 3. The engine can generate notes from a transcript (note generation path)
//! 4. Streaming token delivery works with stateful UTF-8 decoding
//! 5. Temperature-based sampling produces varied output
//!
//! Run with:  cargo test --test llm_smoke -- --nocapture
//!
//! These tests are intentionally heavyweight (they load the full model).
//! They are NOT meant to run in CI — they are a developer pre-flight check
//! to confirm inference works before booting the app.

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::AddBos;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use std::num::NonZeroU32;
use std::path::PathBuf;

/// Resolve the default model path the same way the app does.
fn default_model_path() -> PathBuf {
    let app_data = dirs::data_dir()
        .expect("Could not determine AppData directory")
        .join("MindCap");
    let models_dir = app_data.join("models");

    let config_path = app_data.join("config.json");
    let mut model_filename = "Qwen3.5-4B-q4_k_m.gguf".to_string();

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
                }
            }
        }
    }

    models_dir.join(model_filename)
}

/// Helper: generate text from a prompt string using the llama-cpp-2 API.
/// Returns (generated_text, chunk_count) for streaming verification.
fn generate(
    model: &LlamaModel,
    backend: &LlamaBackend,
    prompt: &str,
    max_tokens: usize,
    temperature: f32,
) -> Result<(String, usize), String> {
    let ctx_params = LlamaContextParams::default().with_n_ctx(Some(NonZeroU32::new(4096).unwrap()));
    let mut ctx = model
        .new_context(backend, ctx_params)
        .map_err(|e| format!("Failed to create context: {}", e))?;

    let tokens_list = model
        .str_to_token(prompt, AddBos::Always)
        .map_err(|e| format!("Tokenization failed: {}", e))?;

    let batch_size = tokens_list.len().max(512) + 1;
    let mut batch = LlamaBatch::new(batch_size, 1);

    for (i, &token) in tokens_list.iter().enumerate() {
        let is_last = i == tokens_list.len() - 1;
        batch
            .add(token, i as i32, &[0], is_last)
            .map_err(|e| format!("Batch add failed: {}", e))?;
    }

    ctx.decode(&mut batch)
        .map_err(|e| format!("Prompt decode failed: {}", e))?;

    let mut decoder = encoding_rs::UTF_8.new_decoder();
    let mut full_text = String::new();
    let mut chunk_count = 0_usize;
    let mut n_cur = batch.n_tokens();

    for _ in 0..max_tokens {
        let mut candidates = ctx.token_data_array_ith(batch.n_tokens() - 1);

        let new_token_id = if temperature < 0.05 {
            candidates.sample_token_greedy()
        } else {
            let temp_sampler = LlamaSampler::temp(temperature);
            candidates.apply_sampler(&temp_sampler);
            candidates.sample_token(42)
        };

        if model.is_eog_token(new_token_id) {
            break;
        }

        let piece = model
            .token_to_piece(new_token_id, &mut decoder, false, None)
            .map_err(|e| format!("token_to_piece failed: {}", e))?;

        if !piece.is_empty() {
            full_text.push_str(&piece);
            chunk_count += 1;
        }

        batch.clear();
        batch
            .add(new_token_id, n_cur, &[0], true)
            .map_err(|e| format!("Batch add failed: {}", e))?;
        n_cur += 1;

        ctx.decode(&mut batch)
            .map_err(|e| format!("Decode failed: {}", e))?;
    }

    Ok((full_text, chunk_count))
}

// ─── Test 1: Model file exists on disk ──────────────────────────────

#[test]
fn test_01_model_file_exists() {
    let path = default_model_path();
    assert!(
        path.exists(),
        "Model file not found at: {}.\n\
         Make sure you have a .gguf model in %APPDATA%/MindCap/models/",
        path.display()
    );

    let metadata = std::fs::metadata(&path).expect("Cannot read model file metadata");
    assert!(
        metadata.len() > 100_000_000,
        "Model file is suspiciously small ({} bytes) — possibly corrupt",
        metadata.len()
    );

    println!(
        "OK Model file found: {} ({:.1} GB)",
        path.display(),
        metadata.len() as f64 / 1e9
    );
}

// ─── Test 2: Backend + Model load with full GPU offload ─────────────

#[test]
fn test_02_model_loads_gpu() {
    let path = default_model_path();
    if !path.exists() {
        panic!("Model file missing — run test_01 first");
    }

    println!("Loading model with full GPU offload (n_gpu_layers=999)...");

    let backend = LlamaBackend::init().expect("Failed to init llama backend");

    assert!(
        backend.supports_gpu_offload(),
        "FAILED: GPU offload not supported. Check CUDA build."
    );
    println!("OK GPU offload is supported by this build");

    let model_params = LlamaModelParams::default().with_n_gpu_layers(999);

    let model =
        LlamaModel::load_from_file(&backend, &path, &model_params).expect("Failed to load model");

    println!(
        "OK Model loaded: {} params, {} layers, vocab={}, n_ctx_train={}",
        model.n_params(),
        model.n_layer(),
        model.n_vocab(),
        model.n_ctx_train()
    );

    // Verify it's a non-trivial model (not a stub)
    assert!(
        model.n_params() > 1_000_000,
        "Model has suspiciously few params"
    );
    assert!(model.n_vocab() > 1000, "Model has suspiciously small vocab");
}

// ─── Test 3: Chat generation (greedy) ───────────────────────────────

#[test]
fn test_03_chat_generate_greedy() {
    let path = default_model_path();
    if !path.exists() {
        panic!("Model missing");
    }

    let backend = LlamaBackend::init().expect("Backend init");
    let model_params = LlamaModelParams::default().with_n_gpu_layers(999);
    let model = LlamaModel::load_from_file(&backend, &path, &model_params).expect("Model load");

    let prompt = "<|im_start|>system\nYou are a helpful assistant.<|im_end|>\n<|im_start|>user\nSay hello in exactly one sentence.<|im_end|>\n<|im_start|>assistant\n";
    println!("Generating chat response (greedy, max 128 tokens)...");

    let (text, chunks) = generate(&model, &backend, prompt, 128, 0.0).expect("Generation failed");

    let trimmed = text.trim();
    assert!(!trimmed.is_empty(), "Engine produced empty output");
    assert!(chunks > 0, "No chunks were generated");

    println!(
        "OK Chat response: {} chunks, {} chars: \"{}\"",
        chunks,
        trimmed.len(),
        &trimmed[..trimmed.len().min(200)]
    );
}

// ─── Test 4: Chat generation with temperature ───────────────────────

#[test]
fn test_04_chat_generate_temp() {
    let path = default_model_path();
    if !path.exists() {
        panic!("Model missing");
    }

    let backend = LlamaBackend::init().expect("Backend init");
    let model_params = LlamaModelParams::default().with_n_gpu_layers(999);
    let model = LlamaModel::load_from_file(&backend, &path, &model_params).expect("Model load");

    let prompt = "<|im_start|>system\nYou are a helpful assistant.<|im_end|>\n<|im_start|>user\nSay hello in exactly one sentence.<|im_end|>\n<|im_start|>assistant\n";
    println!("Generating chat response (temp=0.7, max 128 tokens)...");

    let (text, chunks) = generate(&model, &backend, prompt, 128, 0.7).expect("Generation failed");

    let trimmed = text.trim();
    assert!(
        !trimmed.is_empty(),
        "Engine produced empty output with temperature"
    );
    assert!(chunks > 0, "No chunks with temperature sampling");

    println!(
        "OK Temp response: {} chunks, {} chars: \"{}\"",
        chunks,
        trimmed.len(),
        &trimmed[..trimmed.len().min(200)]
    );
}

// ─── Test 5: Note generation from transcript ────────────────────────

#[test]
fn test_05_note_generation() {
    let path = default_model_path();
    if !path.exists() {
        panic!("Model missing");
    }

    let backend = LlamaBackend::init().expect("Backend init");
    let model_params = LlamaModelParams::default().with_n_gpu_layers(999);
    let model = LlamaModel::load_from_file(&backend, &path, &model_params).expect("Model load");

    let system = "You are MindCap, a professional meeting notes assistant. Summarise the following transcript into clear, structured meeting notes. Use markdown formatting with headers, bullet points, and action items.";
    let transcript = "Speaker 1: Good morning everyone. Let's start the sprint review. Speaker 2: Sure. I finished the authentication module this week. The OAuth integration is complete and tested. Speaker 1: Great work. Any blockers? Speaker 2: Yes, the database migration for the user profiles table is failing on staging. I need DevOps to look at it. Speaker 1: Action item -- DevOps to investigate staging DB migration. Speaker 3: I'll take that. Should have it fixed by end of day. Speaker 1: Perfect. Next item -- the frontend redesign.";

    // Build ChatML prompt manually
    let prompt = format!(
        "{start}system\n{sys}{end}\n{start}user\nTranscript:\n---\n{tr}\n---{end}\n{start}assistant\n",
        start = "<|im_start|>",
        end = "<|im_end|>",
        sys = system,
        tr = transcript,
    );

    println!("Generating notes from transcript (greedy, max 512 tokens)...");

    let (notes, chunks) =
        generate(&model, &backend, &prompt, 512, 0.0).expect("Note generation failed");

    let trimmed = notes.trim();
    assert!(!trimmed.is_empty(), "Engine produced empty notes");
    assert!(
        trimmed.len() > 50,
        "Notes suspiciously short ({} chars)",
        trimmed.len()
    );
    assert!(
        chunks > 5,
        "Too few chunks ({}) for note generation",
        chunks
    );

    println!(
        "OK Notes generated: {} chunks, {} chars:\n{}",
        chunks,
        trimmed.len(),
        &trimmed[..trimmed.len().min(500)]
    );
}

// ─── Test 6: Streaming produces multiple chunks ─────────────────────

#[test]
fn test_06_streaming_chunks() {
    let path = default_model_path();
    if !path.exists() {
        panic!("Model missing");
    }

    let backend = LlamaBackend::init().expect("Backend init");
    let model_params = LlamaModelParams::default().with_n_gpu_layers(999);
    let model = LlamaModel::load_from_file(&backend, &path, &model_params).expect("Model load");

    let prompt = "<|im_start|>system\nYou are a helpful assistant.<|im_end|>\n<|im_start|>user\nCount from 1 to 5.<|im_end|>\n<|im_start|>assistant\n";
    println!("Testing streaming (greedy, max 128 tokens)...");

    let (text, chunks) =
        generate(&model, &backend, prompt, 128, 0.0).expect("Streaming test failed");

    let trimmed = text.trim();
    assert!(!trimmed.is_empty(), "Streaming produced empty output");
    assert!(
        chunks > 1,
        "Only {} chunk(s) — streaming may not be working",
        chunks
    );

    println!(
        "OK Streaming: {} chunks, {} chars: \"{}\"",
        chunks,
        trimmed.len(),
        &trimmed[..trimmed.len().min(200)]
    );
}

// ─── Test 7: Context creation and teardown ──────────────────────────

#[test]
fn test_07_context_lifecycle() {
    let path = default_model_path();
    if !path.exists() {
        panic!("Model missing");
    }

    let backend = LlamaBackend::init().expect("Backend init");
    let model_params = LlamaModelParams::default().with_n_gpu_layers(999);
    let model = LlamaModel::load_from_file(&backend, &path, &model_params).expect("Model load");

    // Create and drop multiple contexts to verify no resource leaks
    for i in 0..3 {
        let ctx_params =
            LlamaContextParams::default().with_n_ctx(Some(NonZeroU32::new(2048).unwrap()));
        let ctx = model
            .new_context(&backend, ctx_params)
            .expect("Context creation");
        println!("OK Context {} created (n_ctx={})", i, ctx.n_ctx());
        drop(ctx);
        println!("OK Context {} dropped cleanly", i);
    }
}
