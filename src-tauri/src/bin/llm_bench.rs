#[path = "../bench_harness.rs"]
mod bench_harness;

use bench_harness::{
    add_failed_check, build_weighted_run_summary, load_manifest_from_str, render_markdown_summary,
    score_output, BenchmarkCase, BenchmarkRunSummary, CandidateModel, CaseScore,
};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{AddBos, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use serde::Serialize;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    manifest_path: String,
    model_path: String,
    model_id: String,
    out_dir: String,
    case_filter: Option<String>,
    dry_run: bool,
    n_gpu_layers: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChatTemplate {
    ChatML,
    Gemma,
    Llama3,
    Phi,
    Mistral,
}

#[derive(Debug, Serialize)]
struct GenerationMetrics {
    load_ms: u128,
    prompt_tokens: usize,
    output_tokens: usize,
    hit_max_output_tokens: bool,
    generation_ms: u128,
    tokens_per_second: f64,
    context_tokens: u32,
}

#[derive(Debug)]
struct GenerationResult {
    text: String,
    metrics: GenerationMetrics,
}

#[derive(Debug, Serialize)]
struct CaseRunArtifact {
    case_id: String,
    title: String,
    score: CaseScore,
    metrics: GenerationMetrics,
    prompt_file: String,
    output_file: String,
}

#[derive(Debug, Serialize)]
struct BenchmarkRunArtifact {
    generated_at: String,
    candidate: Option<CandidateModel>,
    summary: BenchmarkRunSummary,
    cases: Vec<CaseRunArtifact>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CaseArtifactPaths {
    prompt_file: PathBuf,
    output_file: PathBuf,
    json_file: PathBuf,
}

fn parse_args_from<I, S>(args: I) -> Result<CliConfig, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut manifest_path = "../benchmarks/llm/manifest.json".to_string();
    let mut model_path = String::new();
    let mut model_id = String::new();
    let mut out_dir = "../benchmarks/llm/results".to_string();
    let mut case_filter = None;
    let mut dry_run = false;
    let mut n_gpu_layers = 999_u32;

    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--manifest" => {
                i += 1;
                manifest_path = args.get(i).ok_or("--manifest requires a path")?.clone();
            }
            "--model" => {
                i += 1;
                model_path = args.get(i).ok_or("--model requires a GGUF path")?.clone();
            }
            "--model-id" => {
                i += 1;
                model_id = args.get(i).ok_or("--model-id requires an id")?.clone();
            }
            "--out" => {
                i += 1;
                out_dir = args.get(i).ok_or("--out requires a directory")?.clone();
            }
            "--case" => {
                i += 1;
                case_filter = Some(args.get(i).ok_or("--case requires a case id")?.clone());
            }
            "--n-gpu-layers" => {
                i += 1;
                n_gpu_layers = args
                    .get(i)
                    .ok_or("--n-gpu-layers requires a number")?
                    .parse::<u32>()
                    .map_err(|_| "--n-gpu-layers must be a number".to_string())?;
            }
            "--dry-run" => dry_run = true,
            "--help" | "-h" => return Err(usage()),
            unknown => return Err(format!("Unknown argument: {}\n\n{}", unknown, usage())),
        }
        i += 1;
    }

    if !dry_run && model_path.trim().is_empty() {
        return Err("--model is required unless --dry-run is used".to_string());
    }

    if model_id.trim().is_empty() {
        model_id = if model_path.trim().is_empty() {
            "manifest-only".to_string()
        } else {
            Path::new(&model_path)
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_else(|| "local-model".to_string())
        };
    }

    Ok(CliConfig {
        manifest_path,
        model_path,
        model_id,
        out_dir,
        case_filter,
        dry_run,
        n_gpu_layers,
    })
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{}", err);
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let config = parse_args_from(std::env::args())?;
    let manifest_text = std::fs::read_to_string(&config.manifest_path)
        .map_err(|e| format!("Failed to read manifest {}: {}", config.manifest_path, e))?;
    let manifest = load_manifest_from_str(&manifest_text)
        .map_err(|e| format!("Invalid manifest {}: {}", config.manifest_path, e))?;

    let selected_cases: Vec<BenchmarkCase> = manifest
        .cases
        .iter()
        .filter(|case| {
            config
                .case_filter
                .as_ref()
                .map(|filter| filter == &case.id)
                .unwrap_or(true)
        })
        .cloned()
        .collect();

    if selected_cases.is_empty() {
        return Err(format!(
            "No benchmark cases matched filter {:?}",
            config.case_filter
        ));
    }

    let candidate = manifest
        .candidates
        .iter()
        .find(|candidate| candidate.id == config.model_id)
        .cloned();

    if config.dry_run {
        println!(
            "Manifest OK: {} candidates, {} selected cases",
            manifest.candidates.len(),
            selected_cases.len()
        );
        for candidate in &manifest.candidates {
            println!("- {} ({})", candidate.id, candidate.display_name);
        }
        return Ok(());
    }

    let model_path = PathBuf::from(&config.model_path);
    if !model_path.exists() {
        return Err(format!("Model file not found: {}", model_path.display()));
    }

    let run_dir = prepare_run_dir(&config)?;
    let case_dir = run_dir.join("cases");
    std::fs::create_dir_all(&case_dir)
        .map_err(|e| format!("Failed to create case output directory: {}", e))?;

    println!("Loading model: {}", model_path.display());
    let load_start = Instant::now();
    let backend =
        LlamaBackend::init().map_err(|e| format!("Failed to init llama backend: {}", e))?;
    let model_params = LlamaModelParams::default().with_n_gpu_layers(config.n_gpu_layers);
    let model = LlamaModel::load_from_file(&backend, &model_path, &model_params)
        .map_err(|e| format!("Failed to load model {}: {}", model_path.display(), e))?;
    let load_ms = load_start.elapsed().as_millis();

    println!(
        "Model loaded in {} ms: {} params, {} layers, vocab={}",
        load_ms,
        model.n_params(),
        model.n_layer(),
        model.n_vocab()
    );

    let template = candidate
        .as_ref()
        .and_then(|candidate| candidate.template.as_deref())
        .map(parse_template)
        .unwrap_or_else(|| detect_template(&config.model_id, &model_path));

    let mut case_artifacts = Vec::new();
    let mut weighted_case_scores = Vec::new();

    for case in selected_cases {
        println!("Running case: {} ({})", case.id, case.task);
        let prompt = format_prompt(
            template,
            &config.model_id,
            &case.system_prompt,
            &case.user_prompt,
        );
        let result = generate_case(&model, &backend, &case, &prompt, load_ms)?;
        let mut score = score_output(&case, &result.text);
        if result.metrics.hit_max_output_tokens {
            add_failed_check(&mut score, "hit max output token budget");
        }

        let paths = case_artifact_paths(&case_dir, &case.id);
        std::fs::write(&paths.prompt_file, &prompt).map_err(|e| {
            format!(
                "Failed to write prompt file {}: {}",
                paths.prompt_file.display(),
                e
            )
        })?;
        std::fs::write(&paths.output_file, &result.text).map_err(|e| {
            format!(
                "Failed to write output file {}: {}",
                paths.output_file.display(),
                e
            )
        })?;

        let artifact = CaseRunArtifact {
            case_id: case.id.clone(),
            title: case.title.clone(),
            score: score.clone(),
            metrics: result.metrics,
            prompt_file: paths.prompt_file.to_string_lossy().to_string(),
            output_file: paths.output_file.to_string_lossy().to_string(),
        };

        let json = serde_json::to_string_pretty(&artifact)
            .map_err(|e| format!("Failed to serialize case artifact: {}", e))?;
        std::fs::write(&paths.json_file, json).map_err(|e| {
            format!(
                "Failed to write case artifact {}: {}",
                paths.json_file.display(),
                e
            )
        })?;

        println!(
            "Case {}: {} score={:.2}",
            case.id,
            if score.passed { "PASS" } else { "FAIL" },
            score.score
        );

        weighted_case_scores.push((case.clone(), score));
        case_artifacts.push(artifact);
    }

    let summary = build_weighted_run_summary(
        &config.model_id,
        &model_path.to_string_lossy(),
        weighted_case_scores,
    );
    let run_artifact = BenchmarkRunArtifact {
        generated_at: chrono::Local::now().to_rfc3339(),
        candidate,
        summary: summary.clone(),
        cases: case_artifacts,
    };

    let summary_json = serde_json::to_string_pretty(&run_artifact)
        .map_err(|e| format!("Failed to serialize run summary: {}", e))?;
    std::fs::write(run_dir.join("summary.json"), summary_json)
        .map_err(|e| format!("Failed to write summary.json: {}", e))?;
    std::fs::write(
        run_dir.join("summary.md"),
        render_markdown_summary(&summary),
    )
    .map_err(|e| format!("Failed to write summary.md: {}", e))?;

    println!("Benchmark complete: {}", run_dir.display());
    Ok(())
}

fn usage() -> String {
    [
        "Usage:",
        "  cargo run --bin llm_bench -- --manifest ../benchmarks/llm/manifest.json --model ../Models/Qwen3.5-4B-q4_k_m.gguf --model-id current-qwen",
        "",
        "Options:",
        "  --manifest <path>       Benchmark manifest JSON",
        "  --model <path>          Local GGUF file to evaluate",
        "  --model-id <id>         Candidate id from manifest, or a custom run id",
        "  --out <dir>             Result directory",
        "  --case <id>             Run one case only",
        "  --n-gpu-layers <n>      llama.cpp GPU layer offload count (default: 999)",
        "  --dry-run               Validate manifest and list candidates without loading a model",
    ]
    .join("\n")
}

fn prepare_run_dir(config: &CliConfig) -> Result<PathBuf, String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let run_dir = PathBuf::from(&config.out_dir).join(format!(
        "{}-{}",
        stamp,
        safe_file_segment(&config.model_id)
    ));
    std::fs::create_dir_all(&run_dir).map_err(|e| {
        format!(
            "Failed to create result directory {}: {}",
            run_dir.display(),
            e
        )
    })?;
    Ok(run_dir)
}

fn case_artifact_paths(case_dir: &Path, case_id: &str) -> CaseArtifactPaths {
    let stem = safe_file_segment(case_id);
    CaseArtifactPaths {
        prompt_file: case_dir.join(format!("{}.prompt.txt", stem)),
        output_file: case_dir.join(format!("{}.md", stem)),
        json_file: case_dir.join(format!("{}.json", stem)),
    }
}

fn parse_template(template: &str) -> ChatTemplate {
    match template.to_lowercase().as_str() {
        "gemma" | "gemma4" => ChatTemplate::Gemma,
        "llama3" | "llama" => ChatTemplate::Llama3,
        "phi" | "phi4" => ChatTemplate::Phi,
        "mistral" | "ministral" => ChatTemplate::Mistral,
        _ => ChatTemplate::ChatML,
    }
}

fn detect_template(model_id: &str, model_path: &Path) -> ChatTemplate {
    let joined = format!(
        "{} {}",
        model_id.to_lowercase(),
        model_path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    );

    if joined.contains("gemma") {
        ChatTemplate::Gemma
    } else if joined.contains("llama") {
        ChatTemplate::Llama3
    } else if joined.contains("phi") {
        ChatTemplate::Phi
    } else if joined.contains("mistral") || joined.contains("ministral") {
        ChatTemplate::Mistral
    } else {
        ChatTemplate::ChatML
    }
}

fn format_prompt(template: ChatTemplate, model_id: &str, system: &str, user: &str) -> String {
    let mut system_prompt = system.to_string();
    if model_id.to_lowercase().contains("qwen3")
        && !system_prompt.contains("/think")
        && !system_prompt.contains("/no_think")
        && !user.contains("/think")
        && !user.contains("/no_think")
    {
        system_prompt.push_str("\n/no_think");
    }

    match template {
        ChatTemplate::ChatML => format!(
            "<|im_start|>system\n{}<|im_end|>\n<|im_start|>user\n{}<|im_end|>\n<|im_start|>assistant\n",
            system_prompt, user
        ),
        ChatTemplate::Gemma => format!(
            "<start_of_turn>user\n{}\n\n{}<end_of_turn>\n<start_of_turn>model\n",
            system_prompt, user
        ),
        ChatTemplate::Llama3 => format!(
            "<|begin_of_text|><|start_header_id|>system<|end_header_id|>\n\n{}<|eot_id|><|start_header_id|>user<|end_header_id|>\n\n{}<|eot_id|><|start_header_id|>assistant<|end_header_id|>\n\n",
            system_prompt, user
        ),
        ChatTemplate::Phi => format!(
            "<|system|>\n{}<|end|>\n<|user|>\n{}<|end|>\n<|assistant|>\n",
            system_prompt, user
        ),
        ChatTemplate::Mistral => format!("[INST] {}\n\n{} [/INST]", system_prompt, user),
    }
}

fn generate_case(
    model: &LlamaModel,
    backend: &LlamaBackend,
    case: &BenchmarkCase,
    prompt: &str,
    load_ms: u128,
) -> Result<GenerationResult, String> {
    let context_tokens = case.max_context_tokens.clamp(512, 131_072);
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(Some(NonZeroU32::new(context_tokens).unwrap()))
        .with_n_batch(context_tokens)
        .with_n_ubatch(512);
    let mut ctx = model
        .new_context(backend, ctx_params)
        .map_err(|e| format!("Failed to create context: {}", e))?;

    let tokens_list = model
        .str_to_token(prompt, AddBos::Always)
        .map_err(|e| format!("Tokenization failed: {}", e))?;
    if tokens_list.len() >= context_tokens as usize {
        return Err(format!(
            "Prompt for case {} is {} tokens, exceeding {} token context",
            case.id,
            tokens_list.len(),
            context_tokens
        ));
    }

    let batch_size = (tokens_list.len() + 1).max(512);
    let mut batch = LlamaBatch::new(batch_size, 1);
    for (i, &token) in tokens_list.iter().enumerate() {
        batch
            .add(token, i as i32, &[0], i == tokens_list.len() - 1)
            .map_err(|e| format!("Failed to add prompt token {} to batch: {}", i, e))?;
    }
    ctx.decode(&mut batch)
        .map_err(|e| format!("Failed to decode prompt batch: {}", e))?;

    let generation_start = Instant::now();
    let mut decoder = encoding_rs::UTF_8.new_decoder();
    let mut final_response = String::new();
    let mut output_tokens = 0_usize;
    let mut n_cur = batch.n_tokens();

    for _ in 0..case.max_output_tokens {
        let mut candidates = ctx.token_data_array_ith(batch.n_tokens() - 1);
        let new_token_id = if case.temperature < 0.05 {
            candidates.sample_token_greedy()
        } else {
            let temp_sampler = LlamaSampler::temp(case.temperature);
            candidates.apply_sampler(&temp_sampler);
            candidates.sample_token(42)
        };

        if model.is_eog_token(new_token_id) {
            break;
        }

        output_tokens += 1;
        let piece = model
            .token_to_piece(new_token_id, &mut decoder, false, None)
            .map_err(|e| format!("token_to_piece failed: {}", e))?;
        final_response.push_str(&piece);

        batch.clear();
        batch
            .add(new_token_id, n_cur, &[0], true)
            .map_err(|e| format!("Failed to add generated token at pos {}: {}", n_cur, e))?;
        n_cur += 1;
        ctx.decode(&mut batch)
            .map_err(|e| format!("Decode failed at generation pos {}: {}", n_cur, e))?;
    }

    let generation_ms = generation_start.elapsed().as_millis();
    let tokens_per_second = if generation_ms == 0 {
        0.0
    } else {
        output_tokens as f64 / (generation_ms as f64 / 1000.0)
    };

    Ok(GenerationResult {
        text: final_response.trim().to_string(),
        metrics: GenerationMetrics {
            load_ms,
            prompt_tokens: tokens_list.len(),
            output_tokens,
            hit_max_output_tokens: output_tokens >= case.max_output_tokens,
            generation_ms,
            tokens_per_second,
            context_tokens,
        },
    })
}

fn safe_file_segment(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_accepts_required_paths_and_optional_case() {
        let config = parse_args_from([
            "llm_bench",
            "--manifest",
            "../benchmarks/llm/manifest.json",
            "--model",
            "../Models/Qwen3.5-4B-q4_k_m.gguf",
            "--model-id",
            "current-qwen",
            "--out",
            "../benchmarks/llm/results",
            "--case",
            "notes-core",
        ])
        .expect("args should parse");

        assert_eq!(config.manifest_path, "../benchmarks/llm/manifest.json");
        assert_eq!(config.model_id, "current-qwen");
        assert_eq!(config.case_filter, Some("notes-core".to_string()));
        assert_eq!(config.n_gpu_layers, 999);
    }

    #[test]
    fn parse_args_rejects_missing_model_for_non_dry_run() {
        let error = parse_args_from([
            "llm_bench",
            "--manifest",
            "../benchmarks/llm/manifest.json",
            "--model-id",
            "current-qwen",
        ])
        .unwrap_err();

        assert!(error.contains("--model"));
    }

    #[test]
    fn gemma_prompt_uses_user_turn_with_embedded_system_instruction() {
        let prompt = format_prompt(
            ChatTemplate::Gemma,
            "gemma-4-e2b-it-q4km",
            "System.",
            "User.",
        );

        assert!(!prompt.contains("<start_of_turn>system"));
        assert!(prompt.contains("<start_of_turn>user\nSystem.\n\nUser."));
        assert!(prompt.ends_with("<start_of_turn>model\n"));
    }

    #[test]
    fn qwen3_prompt_adds_no_think_guardrail() {
        let prompt = format_prompt(ChatTemplate::ChatML, "qwen3-4b-q4km", "System.", "User.");

        assert!(prompt.contains("/no_think"));
        assert!(prompt.contains("<|im_start|>assistant"));
    }

    #[test]
    fn case_artifact_paths_sanitize_case_id_and_include_prompt_file() {
        let paths = case_artifact_paths(Path::new("cases"), "notes/core:1");

        assert_eq!(
            paths.prompt_file,
            PathBuf::from("cases").join("notes-core-1.prompt.txt")
        );
        assert_eq!(
            paths.output_file,
            PathBuf::from("cases").join("notes-core-1.md")
        );
        assert_eq!(
            paths.json_file,
            PathBuf::from("cases").join("notes-core-1.json")
        );
    }
}
