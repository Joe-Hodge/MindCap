use mindcap_lib::bench_harness::{
    build_run_metadata, detect_nvidia_smi_hardware, BenchmarkRunMetadata, BenchmarkRunMetadataInput,
};
use mindcap_lib::chat_endurance_bench::{
    load_chat_endurance_manifest_from_str, ChatEnduranceMode, ChatEnduranceScript,
    ChatEnduranceScriptScore,
};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[cfg(feature = "local-llm")]
use mindcap_lib::chat_endurance_bench::{
    render_chat_endurance_prompt_at_turn, score_chat_endurance_script,
};
use mindcap_lib::chat_endurance_bench::ChatEndurancePromptProfile;

fn parse_prompt_profile(value: &str) -> Result<ChatEndurancePromptProfile, String> {
    match value {
        "current" | "compact" => Ok(ChatEndurancePromptProfile::Compact),
        "complete-answers" => Ok(ChatEndurancePromptProfile::CompleteAnswers),
        other => Err(format!(
            "Unknown prompt variant '{}': expected compact or complete-answers",
            other
        )),
    }
}

#[cfg(feature = "local-llm")]
use {
    llama_cpp_2::context::params::LlamaContextParams,
    llama_cpp_2::llama_backend::LlamaBackend,
    llama_cpp_2::llama_batch::LlamaBatch,
    llama_cpp_2::model::params::LlamaModelParams,
    llama_cpp_2::model::{AddBos, LlamaModel},
    llama_cpp_2::sampling::LlamaSampler,
    std::num::NonZeroU32,
    std::time::Instant,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    fixtures_path: String,
    model_path: String,
    model_id: String,
    out_dir: String,
    script_filter: Option<String>,
    dry_run: bool,
    n_gpu_layers: u32,
    context_tokens: u32,
    max_output_tokens: usize,
    mode: ChatEnduranceMode,
    run_label: String,
    suite_version: String,
    prompt_variant: String,
}

#[cfg_attr(not(feature = "local-llm"), allow(dead_code))]
#[derive(Debug, Serialize)]
struct ChatEnduranceRunArtifact {
    generated_at: String,
    metadata: BenchmarkRunMetadata,
    fixture_count: usize,
    run_count: usize,
    passed_count: usize,
    average_passed_turns: f32,
    scripts: Vec<ChatEnduranceScriptRunArtifact>,
}

#[cfg_attr(not(feature = "local-llm"), allow(dead_code))]
#[derive(Debug, Serialize)]
struct ChatEnduranceScriptRunArtifact {
    script_id: String,
    title: String,
    score: ChatEnduranceScriptScore,
    metrics: Vec<GenerationMetrics>,
    prompt_files: Vec<String>,
    output_files: Vec<String>,
}

#[cfg_attr(not(feature = "local-llm"), allow(dead_code))]
#[derive(Debug, Clone, Serialize)]
struct GenerationMetrics {
    prompt_chars: usize,
    prompt_tokens: usize,
    output_tokens: usize,
    generation_ms: u128,
    tokens_per_second: f64,
    hit_max_output_tokens: bool,
}

#[cfg(feature = "local-llm")]
struct GenerationResult {
    text: String,
    metrics: GenerationMetrics,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{}", err);
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let config = parse_args_from(std::env::args())?;
    let manifest_text = std::fs::read_to_string(&config.fixtures_path)
        .map_err(|e| format!("Failed to read fixtures {}: {}", config.fixtures_path, e))?;
    let manifest = load_chat_endurance_manifest_from_str(&manifest_text)
        .map_err(|e| format!("Invalid fixtures {}: {}", config.fixtures_path, e))?;
    let selected_scripts = manifest
        .scripts
        .iter()
        .filter(|script| {
            config
                .script_filter
                .as_ref()
                .map(|filter| filter == &script.id)
                .unwrap_or(true)
        })
        .cloned()
        .collect::<Vec<_>>();

    if selected_scripts.is_empty() {
        return Err(format!(
            "No scripts matched filter {:?}",
            config.script_filter
        ));
    }

    if config.dry_run {
        println!(
            "Chat endurance fixtures OK: {} selected scripts",
            selected_scripts.len()
        );
        for script in &selected_scripts {
            println!("- {}: turns={}", script.id, script.turns.len());
        }
        return Ok(());
    }

    run_generation(config, manifest.scripts.len(), selected_scripts)
}

fn parse_args_from<I, S>(args: I) -> Result<CliConfig, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut fixtures_path = "../benchmarks/chat-endurance/fixtures/manifest.json".to_string();
    let mut model_path = String::new();
    let mut model_id = String::new();
    let mut out_dir = "../benchmarks/chat-endurance/results".to_string();
    let mut script_filter = None;
    let mut dry_run = false;
    let mut n_gpu_layers = 999_u32;
    let mut context_tokens = 8192_u32;
    let mut max_output_tokens = 180_usize;
    let mut mode = ChatEnduranceMode::RollingState;
    let mut run_label = "baseline".to_string();
    let mut suite_version = "2026-05-18".to_string();
    let mut prompt_variant = "current".to_string();

    let args = args.into_iter().map(Into::into).collect::<Vec<String>>();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--fixtures" => {
                i += 1;
                fixtures_path = args.get(i).ok_or("--fixtures requires a path")?.clone();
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
            "--script" => {
                i += 1;
                script_filter = Some(args.get(i).ok_or("--script requires a script id")?.clone());
            }
            "--context-tokens" => {
                i += 1;
                context_tokens = args
                    .get(i)
                    .ok_or("--context-tokens requires a number")?
                    .parse::<u32>()
                    .map_err(|_| "--context-tokens must be a number".to_string())?;
            }
            "--max-output-tokens" => {
                i += 1;
                max_output_tokens = args
                    .get(i)
                    .ok_or("--max-output-tokens requires a number")?
                    .parse::<usize>()
                    .map_err(|_| "--max-output-tokens must be a number".to_string())?;
            }
            "--mode" => {
                i += 1;
                mode = parse_mode(args.get(i).ok_or("--mode requires a value")?)?;
            }
            "--run-label" => {
                i += 1;
                run_label = args.get(i).ok_or("--run-label requires a value")?.clone();
            }
            "--suite-version" => {
                i += 1;
                suite_version = args
                    .get(i)
                    .ok_or("--suite-version requires a value")?
                    .clone();
            }
            "--prompt-variant" => {
                i += 1;
                prompt_variant = args
                    .get(i)
                    .ok_or("--prompt-variant requires a value")?
                    .clone();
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
        fixtures_path,
        model_path,
        model_id,
        out_dir,
        script_filter,
        dry_run,
        n_gpu_layers,
        context_tokens,
        max_output_tokens,
        mode,
        run_label,
        suite_version,
        prompt_variant,
    })
}

fn parse_mode(value: &str) -> Result<ChatEnduranceMode, String> {
    match value {
        "stateless" => Ok(ChatEnduranceMode::Stateless),
        "raw-history" => Ok(ChatEnduranceMode::RawHistory),
        "rolling-state" => Ok(ChatEnduranceMode::RollingState),
        "rag-plus-state" => Ok(ChatEnduranceMode::RagPlusState),
        _ => Err(format!(
            "Unknown mode: {}. Expected stateless, raw-history, rolling-state, or rag-plus-state",
            value
        )),
    }
}

fn usage() -> String {
    [
        "Usage:",
        "  cargo run --bin chat_endurance_bench --no-default-features -- --dry-run",
        "  cargo run --bin chat_endurance_bench -- --model ../Models/gemma-4-E4B-it-Q4_K_M.gguf --model-id gemma-endurance",
        "",
        "Options:",
        "  --fixtures <path>          Chat endurance fixture manifest JSON",
        "  --model <path>             Local GGUF file to evaluate",
        "  --model-id <id>            Candidate id for reporting",
        "  --out <dir>                Result directory",
        "  --script <id>              Run one script only",
        "  --context-tokens <n>       llama.cpp context size (default: 8192)",
        "  --max-output-tokens <n>    Maximum generated tokens per turn (default: 180)",
        "  --mode <mode>              stateless, raw-history, rolling-state, or rag-plus-state",
        "  --run-label <label>        Run label for comparison reports (default: baseline)",
        "  --suite-version <version>  Suite version for fair comparison checks (default: 2026-05-18)",
        "  --prompt-variant <name>    Prompt profile: compact (default) or complete-answers",
        "  --n-gpu-layers <n>         llama.cpp GPU layer offload count (default: 999)",
        "  --dry-run                  Validate fixtures without loading a model",
    ]
    .join("\n")
}

#[cfg(feature = "local-llm")]
fn run_generation(
    config: CliConfig,
    fixture_count: usize,
    selected_scripts: Vec<ChatEnduranceScript>,
) -> Result<(), String> {
    let model_path = PathBuf::from(&config.model_path);
    if !model_path.exists() {
        return Err(format!("Model file not found: {}", model_path.display()));
    }

    let run_dir = prepare_run_dir(&config)?;
    let script_dir = run_dir.join("scripts");
    std::fs::create_dir_all(&script_dir)
        .map_err(|e| format!("Failed to create script output directory: {}", e))?;

    println!("Loading model: {}", model_path.display());
    let backend =
        LlamaBackend::init().map_err(|e| format!("Failed to init llama backend: {}", e))?;
    let model_params = LlamaModelParams::default().with_n_gpu_layers(config.n_gpu_layers);
    let model = LlamaModel::load_from_file(&backend, &model_path, &model_params)
        .map_err(|e| format!("Failed to load model {}: {}", model_path.display(), e))?;

    let mut script_artifacts = Vec::new();
    for script in selected_scripts {
        println!("Running {}", script.id);
        let mut answers = Vec::new();
        let mut metrics = Vec::new();
        let mut prompt_files = Vec::new();
        let mut output_files = Vec::new();

        let prompt_profile = parse_prompt_profile(&config.prompt_variant)?;
        for turn_index in 0..script.turns.len() {
            let prompt = render_chat_endurance_prompt_at_turn(
                &script,
                turn_index,
                config.mode,
                &answers,
                prompt_profile,
            )
            .ok_or_else(|| {
                format!("Failed to render prompt for {}#{}", script.id, turn_index)
            })?;
            let generation = generate_text(
                &model,
                &backend,
                &format_gemma_prompt(&prompt),
                config.max_output_tokens,
                0.3,
                config.context_tokens,
            )?;

            let stem = safe_file_segment(&format!("{}-turn-{}", script.id, turn_index + 1));
            let prompt_file = script_dir.join(format!("{}.prompt.txt", stem));
            let output_file = script_dir.join(format!("{}.output.md", stem));
            std::fs::write(&prompt_file, &prompt)
                .map_err(|e| format!("Failed to write prompt file: {}", e))?;
            std::fs::write(&output_file, &generation.text)
                .map_err(|e| format!("Failed to write output file: {}", e))?;

            answers.push(generation.text);
            metrics.push(generation.metrics);
            prompt_files.push(prompt_file.to_string_lossy().to_string());
            output_files.push(output_file.to_string_lossy().to_string());
        }

        let score = score_chat_endurance_script(&script, &answers);
        println!(
            "{}: {} passed_turns={}/{} first_failed={:?}",
            script.id,
            if score.passed { "PASS" } else { "FAIL" },
            score.passed_turn_count,
            score.turn_count,
            score.first_failed_turn_index.map(|index| index + 1)
        );

        script_artifacts.push(ChatEnduranceScriptRunArtifact {
            script_id: script.id,
            title: script.title,
            score,
            metrics,
            prompt_files,
            output_files,
        });
    }

    let summary = build_run_artifact(&config, &model_path, fixture_count, script_artifacts);
    let summary_json = serde_json::to_string_pretty(&summary)
        .map_err(|e| format!("Failed to serialize summary: {}", e))?;
    std::fs::write(run_dir.join("summary.json"), summary_json)
        .map_err(|e| format!("Failed to write summary.json: {}", e))?;
    std::fs::write(
        run_dir.join("summary.md"),
        render_markdown_summary(&summary),
    )
    .map_err(|e| format!("Failed to write summary.md: {}", e))?;

    println!("Chat endurance benchmark complete: {}", run_dir.display());
    Ok(())
}

#[cfg(not(feature = "local-llm"))]
fn run_generation(
    _config: CliConfig,
    _fixture_count: usize,
    _selected_scripts: Vec<ChatEnduranceScript>,
) -> Result<(), String> {
    Err("Generation requires rebuilding with the `local-llm` feature.".to_string())
}

#[cfg(feature = "local-llm")]
fn generate_text(
    model: &LlamaModel,
    backend: &LlamaBackend,
    prompt: &str,
    max_output_tokens: usize,
    temperature: f32,
    context_tokens: u32,
) -> Result<GenerationResult, String> {
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(Some(
            NonZeroU32::new(context_tokens.clamp(512, 131_072)).unwrap(),
        ))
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
            "Prompt is {} tokens, exceeding {} token context",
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
    let mut output = String::new();
    let mut output_tokens = 0usize;
    let mut hit_max_output_tokens = true;
    let mut n_cur = batch.n_tokens();

    for _ in 0..max_output_tokens {
        let mut candidates = ctx.token_data_array_ith(batch.n_tokens() - 1);
        let new_token_id = if temperature < 0.05 {
            candidates.sample_token_greedy()
        } else {
            let temp_sampler = LlamaSampler::temp(temperature);
            candidates.apply_sampler(&temp_sampler);
            candidates.sample_token(42)
        };

        if model.is_eog_token(new_token_id) {
            hit_max_output_tokens = false;
            break;
        }

        let piece = model
            .token_to_piece(new_token_id, &mut decoder, false, None)
            .map_err(|e| format!("token_to_piece failed: {}", e))?;
        output.push_str(&piece);
        if let Some(truncated) = truncate_at_chat_stop_sequence(&output) {
            output = truncated;
            hit_max_output_tokens = false;
            break;
        }
        output_tokens += 1;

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
        text: output.trim().to_string(),
        metrics: GenerationMetrics {
            prompt_chars: prompt.chars().count(),
            prompt_tokens: tokens_list.len(),
            output_tokens,
            generation_ms,
            tokens_per_second,
            hit_max_output_tokens,
        },
    })
}

#[cfg_attr(not(any(feature = "local-llm", test)), allow(dead_code))]
fn truncate_at_chat_stop_sequence(value: &str) -> Option<String> {
    ["<end_of_turn>", "<start_of_turn>", "<|turn>", "<turn|>"]
        .iter()
        .filter_map(|marker| value.find(marker))
        .min()
        .map(|index| value[..index].trim().to_string())
}

#[cfg(feature = "local-llm")]
fn format_gemma_prompt(user_prompt: &str) -> String {
    format!(
        "<start_of_turn>user\n{}<end_of_turn>\n<start_of_turn>model\n",
        user_prompt
    )
}

#[cfg_attr(not(feature = "local-llm"), allow(dead_code))]
fn prepare_run_dir(config: &CliConfig) -> Result<PathBuf, String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let run_dir = PathBuf::from(&config.out_dir).join(format!(
        "{}-{}-{}",
        stamp,
        safe_file_segment(&config.model_id),
        config.mode.id()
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

#[cfg_attr(not(feature = "local-llm"), allow(dead_code))]
fn build_run_artifact(
    config: &CliConfig,
    model_path: &Path,
    fixture_count: usize,
    scripts: Vec<ChatEnduranceScriptRunArtifact>,
) -> ChatEnduranceRunArtifact {
    let run_count = scripts.len();
    let passed_count = scripts.iter().filter(|script| script.score.passed).count();
    let average_passed_turns = if scripts.is_empty() {
        0.0
    } else {
        scripts
            .iter()
            .map(|script| script.score.passed_turn_count as f32)
            .sum::<f32>()
            / scripts.len() as f32
    };

    ChatEnduranceRunArtifact {
        generated_at: chrono::Local::now().to_rfc3339(),
        metadata: build_run_metadata(BenchmarkRunMetadataInput {
            suite_id: "chat-endurance".to_string(),
            suite_version: config.suite_version.clone(),
            run_label: config.run_label.clone(),
            model_id: config.model_id.clone(),
            model_path: model_path.to_string_lossy().to_string(),
            run_mode: config.mode.id().to_string(),
            prompt_variant: config.prompt_variant.clone(),
            context_tokens: config.context_tokens,
            max_output_tokens: config.max_output_tokens,
            n_gpu_layers: config.n_gpu_layers,
            hardware: detect_nvidia_smi_hardware(),
        }),
        fixture_count,
        run_count,
        passed_count,
        average_passed_turns,
        scripts,
    }
}

#[cfg_attr(not(feature = "local-llm"), allow(dead_code))]
fn render_markdown_summary(summary: &ChatEnduranceRunArtifact) -> String {
    let mut markdown = String::new();
    markdown.push_str("# MindCap Chat Endurance Benchmark\n\n");
    markdown.push_str(&format!("Model: `{}`\n\n", summary.metadata.model_id));
    markdown.push_str(&format!("Mode: `{}`\n\n", summary.metadata.run_mode));
    markdown.push_str(&format!(
        "Scripts: {} | Passed: {} | Avg passed turns: {:.2}\n\n",
        summary.run_count, summary.passed_count, summary.average_passed_turns
    ));
    markdown.push_str(
        "| Script | Passed | Passed turns | First failed turn | Avg gen ms | Avg tok/s |\n",
    );
    markdown.push_str("|---|---:|---:|---:|---:|---:|\n");
    for script in &summary.scripts {
        let avg_gen_ms = average_generation_ms(&script.metrics);
        let avg_tok_s = average_tokens_per_second(&script.metrics);
        let first_failed = script
            .score
            .first_failed_turn_index
            .map(|index| (index + 1).to_string())
            .unwrap_or_else(|| "-".to_string());
        markdown.push_str(&format!(
            "| {} | {} | {}/{} | {} | {:.0} | {:.2} |\n",
            script.script_id,
            script.score.passed,
            script.score.passed_turn_count,
            script.score.turn_count,
            first_failed,
            avg_gen_ms,
            avg_tok_s
        ));
    }
    markdown.push_str("\n## Failures\n\n");
    for script in &summary.scripts {
        if script.score.passed {
            continue;
        }
        markdown.push_str(&format!("### {}\n\n", script.script_id));
        for turn in &script.score.turns {
            if turn.passed {
                continue;
            }
            markdown.push_str(&format!("Turn {} failed:\n", turn.turn_index + 1));
            for failed in &turn.failed_checks {
                markdown.push_str(&format!("- {}\n", failed));
            }
            markdown.push('\n');
        }
    }
    markdown
}

#[cfg_attr(not(feature = "local-llm"), allow(dead_code))]
fn average_generation_ms(metrics: &[GenerationMetrics]) -> f64 {
    if metrics.is_empty() {
        0.0
    } else {
        metrics
            .iter()
            .map(|metric| metric.generation_ms as f64)
            .sum::<f64>()
            / metrics.len() as f64
    }
}

#[cfg_attr(not(feature = "local-llm"), allow(dead_code))]
fn average_tokens_per_second(metrics: &[GenerationMetrics]) -> f64 {
    if metrics.is_empty() {
        0.0
    } else {
        metrics
            .iter()
            .map(|metric| metric.tokens_per_second)
            .sum::<f64>()
            / metrics.len() as f64
    }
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
    fn parse_args_accepts_dry_run() {
        let config = parse_args_from([
            "chat_endurance_bench",
            "--fixtures",
            "../benchmarks/chat-endurance/fixtures/manifest.json",
            "--script",
            "six-turn-correction-retention",
            "--dry-run",
        ])
        .expect("args should parse");

        assert!(config.dry_run);
        assert_eq!(
            config.script_filter,
            Some("six-turn-correction-retention".to_string())
        );
    }

    #[test]
    fn parse_args_accepts_modes() {
        let config =
            parse_args_from(["chat_endurance_bench", "--mode", "raw-history", "--dry-run"])
                .expect("args should parse");

        assert_eq!(config.mode, ChatEnduranceMode::RawHistory);
    }

    #[test]
    fn parse_args_rejects_missing_model_for_generation() {
        let error = parse_args_from(["chat_endurance_bench", "--model-id", "gemma"]).unwrap_err();

        assert!(error.contains("--model"));
    }

    #[test]
    fn safe_file_segment_removes_unsafe_path_characters() {
        assert_eq!(
            safe_file_segment("chat/endurance:turn 1"),
            "chat-endurance-turn-1"
        );
    }

    #[test]
    fn truncate_at_chat_stop_sequence_removes_template_continuation() {
        let output = "Okay, updated.<end_of_turn>\nUser: What is the status?";

        let truncated = truncate_at_chat_stop_sequence(output).expect("should truncate");

        assert_eq!(truncated, "Okay, updated.");
    }
}
