//! Phase 3 spike: prove the llama-cpp-2 mtmd (multimodal) path works for
//! MindCap's segment-audio enrichment idea.
//!
//! Loads a Gemma 4 GGUF plus an mmproj projector, feeds a WAV segment
//! (16 kHz mono, <= 30 s per Gemma's audio cap) as raw PCM into the model's
//! embedding space, and generates a text response.
//!
//! Build: cargo build --bin mtmd_spike --features local-llm-multimodal
//! Run:   mtmd_spike --model <gguf> --mmproj <mmproj.gguf> --audio <wav> [--prompt <text>]

use std::num::NonZeroU32;
use std::time::Instant;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::mtmd::{
    mtmd_default_marker, MtmdBitmap, MtmdContext, MtmdContextParams, MtmdInputText,
};

struct CliConfig {
    model_path: String,
    mmproj_path: String,
    audio_path: String,
    prompt: String,
    max_output_tokens: usize,
    n_gpu_layers: u32,
    mtmd_cpu: bool,
}

fn parse_args() -> Result<CliConfig, String> {
    let args: Vec<String> = std::env::args().collect();
    let mut model_path = String::new();
    let mut mmproj_path = String::new();
    let mut audio_path = String::new();
    let mut prompt =
        "Listen to this meeting audio segment. Transcribe what is said, then describe the speaker's tone in one sentence.".to_string();
    let mut max_output_tokens = 200_usize;
    let mut n_gpu_layers = 999_u32;
    let mut mtmd_cpu = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--model" => {
                i += 1;
                model_path = args.get(i).ok_or("--model requires a path")?.clone();
            }
            "--mmproj" => {
                i += 1;
                mmproj_path = args.get(i).ok_or("--mmproj requires a path")?.clone();
            }
            "--audio" => {
                i += 1;
                audio_path = args.get(i).ok_or("--audio requires a wav path")?.clone();
            }
            "--prompt" => {
                i += 1;
                prompt = args.get(i).ok_or("--prompt requires text")?.clone();
            }
            "--max-output-tokens" => {
                i += 1;
                max_output_tokens = args
                    .get(i)
                    .ok_or("--max-output-tokens requires a number")?
                    .parse()
                    .map_err(|_| "--max-output-tokens must be a number".to_string())?;
            }
            "--n-gpu-layers" => {
                i += 1;
                n_gpu_layers = args
                    .get(i)
                    .ok_or("--n-gpu-layers requires a number")?
                    .parse()
                    .map_err(|_| "--n-gpu-layers must be a number".to_string())?;
            }
            "--mtmd-cpu" => mtmd_cpu = true,
            unknown => return Err(format!("Unknown argument: {}", unknown)),
        }
        i += 1;
    }

    if model_path.is_empty() || mmproj_path.is_empty() || audio_path.is_empty() {
        return Err(
            "Usage: mtmd_spike --model <gguf> --mmproj <mmproj.gguf> --audio <wav> [--prompt <text>]"
                .to_string(),
        );
    }

    Ok(CliConfig {
        model_path,
        mmproj_path,
        audio_path,
        prompt,
        max_output_tokens,
        n_gpu_layers,
        mtmd_cpu,
    })
}

fn read_wav_as_f32(path: &str) -> Result<(Vec<f32>, u32), String> {
    let mut reader =
        hound::WavReader::open(path).map_err(|e| format!("Failed to open WAV {}: {}", path, e))?;
    let spec = reader.spec();
    if spec.channels != 1 {
        return Err(format!("Expected mono WAV, got {} channels", spec.channels));
    }
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|sample| sample.map(|value| f32::from(value) / 32768.0))
            .collect::<Result<_, _>>()
            .map_err(|e| format!("Failed to read samples: {}", e))?,
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<_, _>>()
            .map_err(|e| format!("Failed to read samples: {}", e))?,
    };
    Ok((samples, spec.sample_rate))
}

fn main() {
    if let Err(err) = run() {
        eprintln!("SPIKE FAILED: {}", err);
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let config = parse_args()?;

    println!("[spike] loading text model: {}", config.model_path);
    let backend = LlamaBackend::init().map_err(|e| format!("backend init failed: {}", e))?;
    let model_params = LlamaModelParams::default().with_n_gpu_layers(config.n_gpu_layers);
    let load_start = Instant::now();
    let model = LlamaModel::load_from_file(&backend, &config.model_path, &model_params)
        .map_err(|e| format!("model load failed: {}", e))?;
    println!("[spike] model loaded in {:.1}s", load_start.elapsed().as_secs_f32());

    println!(
        "[spike] loading mmproj: {} (use_gpu={})",
        config.mmproj_path, !config.mtmd_cpu
    );
    let mut mtmd_params = MtmdContextParams::default();
    if config.mtmd_cpu {
        mtmd_params.use_gpu = false;
    }
    let mtmd_start = Instant::now();
    let mtmd_ctx = MtmdContext::init_from_file(&config.mmproj_path, &model, &mtmd_params)
        .map_err(|e| format!("mtmd init failed: {:?}", e))?;
    println!(
        "[spike] mmproj loaded in {:.1}s | vision={} audio={} audio_rate={:?}",
        mtmd_start.elapsed().as_secs_f32(),
        mtmd_ctx.support_vision(),
        mtmd_ctx.support_audio(),
        mtmd_ctx.get_audio_sample_rate()
    );

    if !mtmd_ctx.support_audio() {
        return Err("mmproj does not support audio input".to_string());
    }

    let (samples, sample_rate) = read_wav_as_f32(&config.audio_path)?;
    let duration_s = samples.len() as f32 / sample_rate as f32;
    println!(
        "[spike] audio: {} samples @ {} Hz ({:.1}s)",
        samples.len(),
        sample_rate,
        duration_s
    );
    if let Some(expected_rate) = mtmd_ctx.get_audio_sample_rate() {
        if expected_rate != sample_rate {
            println!(
                "[spike] WARNING: model expects {} Hz, wav is {} Hz (no resample in spike)",
                expected_rate, sample_rate
            );
        }
    }

    let bitmap = MtmdBitmap::from_audio_data(&samples)
        .map_err(|e| format!("audio bitmap failed: {:?}", e))?;

    // Gemma chat shape with the media marker where the audio belongs.
    let text = format!(
        "<start_of_turn>user\n{}\n{}<end_of_turn>\n<start_of_turn>model\n",
        mtmd_default_marker(),
        config.prompt
    );
    let input_text = MtmdInputText {
        text,
        add_special: true,
        parse_special: true,
    };

    let tokenize_start = Instant::now();
    let chunks = mtmd_ctx
        .tokenize(input_text, &[&bitmap])
        .map_err(|e| format!("mtmd tokenize failed: {:?}", e))?;
    println!(
        "[spike] tokenized into {} chunks, {} tokens, {} positions in {:.2}s",
        chunks.len(),
        chunks.total_tokens(),
        chunks.total_positions(),
        tokenize_start.elapsed().as_secs_f32()
    );

    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(Some(NonZeroU32::new(8192).unwrap()))
        .with_n_batch(2048)
        .with_n_ubatch(512);
    let mut ctx = model
        .new_context(&backend, ctx_params)
        .map_err(|e| format!("context creation failed: {}", e))?;

    let eval_start = Instant::now();
    let n_past = chunks
        .eval_chunks(&mtmd_ctx, &ctx, 0, 0, 1024, true)
        .map_err(|e| format!("eval_chunks failed: {:?}", e))?;
    println!(
        "[spike] prefill (text + audio embed) done in {:.2}s, n_past={}",
        eval_start.elapsed().as_secs_f32(),
        n_past
    );

    // Greedy generation continuing from the multimodal prefill.
    let mut decoder = encoding_rs::UTF_8.new_decoder();
    let mut output = String::new();
    let mut n_cur = n_past;
    let mut batch = LlamaBatch::new(512, 1);
    let generation_start = Instant::now();
    let mut generated_tokens = 0usize;

    for step in 0..config.max_output_tokens {
        let logits_index = if step == 0 { -1 } else { batch.n_tokens() - 1 };
        let mut candidates = ctx.token_data_array_ith(logits_index);
        let new_token_id = candidates.sample_token_greedy();

        if model.is_eog_token(new_token_id) {
            break;
        }
        let piece = model
            .token_to_piece(new_token_id, &mut decoder, false, None)
            .map_err(|e| format!("token_to_piece failed: {}", e))?;
        output.push_str(&piece);
        generated_tokens += 1;

        batch.clear();
        batch
            .add(new_token_id, n_cur, &[0], true)
            .map_err(|e| format!("batch add failed: {}", e))?;
        n_cur += 1;
        ctx.decode(&mut batch)
            .map_err(|e| format!("decode failed: {}", e))?;
    }

    let generation_s = generation_start.elapsed().as_secs_f32();
    println!(
        "[spike] generated {} tokens in {:.1}s ({:.1} tok/s)",
        generated_tokens,
        generation_s,
        generated_tokens as f32 / generation_s.max(0.001)
    );
    println!("\n===== MODEL OUTPUT =====\n{}\n========================", output.trim());
    Ok(())
}
