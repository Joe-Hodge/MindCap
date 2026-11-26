use mindcap_lib::bench_harness::{
    build_run_metadata, detect_nvidia_smi_hardware, BenchmarkRunMetadata, BenchmarkRunMetadataInput,
};
use mindcap_lib::chat_memory_bench::{
    build_chat_memory_context_for_mode_and_policy, compose_chat_memory_prompt,
    load_chat_memory_manifest_from_str, score_chat_memory_retrieval, ChatMemoryBenchCase,
    ChatMemoryContextMode, ChatMemoryRetrievalPolicy, ChatMemoryRetrievalScore, ChatMemorySource,
};
use std::path::{Path, PathBuf};

#[cfg(feature = "local-llm")]
use mindcap_lib::chat_memory_bench::{score_chat_memory_output, ChatMemoryCaseScore};

#[cfg(feature = "local-llm")]
use {
    llama_cpp_2::context::params::LlamaContextParams,
    llama_cpp_2::llama_backend::LlamaBackend,
    llama_cpp_2::llama_batch::LlamaBatch,
    llama_cpp_2::model::params::LlamaModelParams,
    llama_cpp_2::model::{AddBos, LlamaModel},
    llama_cpp_2::sampling::LlamaSampler,
    serde::Serialize,
    std::num::NonZeroU32,
    std::time::Instant,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    fixtures_path: String,
    model_path: String,
    model_id: String,
    out_dir: String,
    case_filter: Option<String>,
    dry_run: bool,
    n_gpu_layers: u32,
    context_tokens: u32,
    max_output_tokens: usize,
    mode: ChatMemoryRunMode,
    run_label: String,
    suite_version: String,
    prompt_variant: String,
    retrieval_policy: ChatMemoryRetrievalPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChatMemoryRunMode {
    FullLoop,
    OracleContext,
    RetrievalOnly,
}

impl ChatMemoryRunMode {
    fn id(self) -> &'static str {
        match self {
            ChatMemoryRunMode::FullLoop => "full-loop",
            ChatMemoryRunMode::OracleContext => "oracle-context",
            ChatMemoryRunMode::RetrievalOnly => "retrieval-only",
        }
    }

    fn context_mode(self) -> ChatMemoryContextMode {
        match self {
            ChatMemoryRunMode::FullLoop => ChatMemoryContextMode::FullLoop,
            ChatMemoryRunMode::OracleContext => ChatMemoryContextMode::Oracle,
            ChatMemoryRunMode::RetrievalOnly => ChatMemoryContextMode::FullLoop,
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct ChatMemoryRetrievalRunArtifact {
    generated_at: String,
    metadata: BenchmarkRunMetadata,
    retrieval_policy: String,
    fixture_count: usize,
    run_count: usize,
    passed_count: usize,
    average_required_source_recall: f32,
    stale_source_count: usize,
    cases: Vec<ChatMemoryRetrievalCaseRunArtifact>,
}

#[derive(Debug, serde::Serialize)]
struct ChatMemoryRetrievalCaseRunArtifact {
    case_id: String,
    title: String,
    question: String,
    score: ChatMemoryRetrievalScore,
    sources: Vec<ChatMemorySource>,
    context_file: String,
}

#[cfg(feature = "local-llm")]
#[derive(Debug, Serialize)]
struct ChatMemoryRunArtifact {
    generated_at: String,
    metadata: BenchmarkRunMetadata,
    retrieval_policy: String,
    model_id: String,
    model_path: String,
    mode: String,
    fixture_count: usize,
    run_count: usize,
    passed_count: usize,
    average_score: f32,
    cases: Vec<ChatMemoryCaseRunArtifact>,
}

#[cfg(feature = "local-llm")]
#[derive(Debug, Serialize)]
struct ChatMemoryCaseRunArtifact {
    case_id: String,
    title: String,
    question: String,
    score: ChatMemoryCaseScore,
    sources: Vec<ChatMemorySource>,
    metrics: GenerationMetrics,
    prompt_file: String,
    output_file: String,
}

#[cfg(feature = "local-llm")]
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
    let manifest = load_chat_memory_manifest_from_str(&manifest_text)
        .map_err(|e| format!("Invalid fixtures {}: {}", config.fixtures_path, e))?;
    let selected_cases = manifest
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
        .collect::<Vec<_>>();

    if selected_cases.is_empty() {
        return Err(format!("No cases matched filter {:?}", config.case_filter));
    }

    if config.dry_run {
        println!(
            "Chat memory fixtures OK: {} selected cases",
            selected_cases.len()
        );
        for case in &selected_cases {
            let context = build_chat_memory_context_for_mode_and_policy(
                case,
                config.mode.context_mode(),
                config.retrieval_policy,
            );
            let (system, user) = compose_chat_memory_prompt(&case.question, &context.context);
            println!(
                "- {}: sources={} prompt_chars={}",
                case.id,
                context.sources.len(),
                system.chars().count() + user.chars().count()
            );
        }
        return Ok(());
    }

    if config.mode == ChatMemoryRunMode::RetrievalOnly {
        return run_retrieval_only(config, manifest.cases.len(), selected_cases);
    }

    run_generation(config, manifest.cases.len(), selected_cases)
}

fn parse_args_from<I, S>(args: I) -> Result<CliConfig, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut fixtures_path = "../benchmarks/chat-memory/fixtures/manifest.json".to_string();
    let mut model_path = String::new();
    let mut model_id = String::new();
    let mut out_dir = "../benchmarks/chat-memory/results".to_string();
    let mut case_filter = None;
    let mut dry_run = false;
    let mut n_gpu_layers = 999_u32;
    let mut context_tokens = 8192_u32;
    let mut max_output_tokens = 320_usize;
    let mut mode = ChatMemoryRunMode::FullLoop;
    let mut run_label = "baseline".to_string();
    let mut suite_version = "2026-05-18".to_string();
    let mut prompt_variant = "current".to_string();
    // recency-balanced reached 1.00 source recall with zero stale sources on
    // 2026-06-11 (keyword-top missed second-best sessions in two cases).
    let mut retrieval_policy = ChatMemoryRetrievalPolicy::RecencyBalanced;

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
            "--case" => {
                i += 1;
                case_filter = Some(args.get(i).ok_or("--case requires a case id")?.clone());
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
            "--retrieval-policy" => {
                i += 1;
                retrieval_policy = parse_retrieval_policy(
                    args.get(i).ok_or("--retrieval-policy requires a value")?,
                )?;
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

    if !dry_run && mode != ChatMemoryRunMode::RetrievalOnly && model_path.trim().is_empty() {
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
        case_filter,
        dry_run,
        n_gpu_layers,
        context_tokens,
        max_output_tokens,
        mode,
        run_label,
        suite_version,
        prompt_variant,
        retrieval_policy,
    })
}

fn parse_mode(value: &str) -> Result<ChatMemoryRunMode, String> {
    match value {
        "full-loop" => Ok(ChatMemoryRunMode::FullLoop),
        "oracle-context" => Ok(ChatMemoryRunMode::OracleContext),
        "retrieval-only" => Ok(ChatMemoryRunMode::RetrievalOnly),
        _ => Err(format!(
            "Unknown mode: {}. Expected full-loop, oracle-context, or retrieval-only",
            value
        )),
    }
}

fn parse_retrieval_policy(value: &str) -> Result<ChatMemoryRetrievalPolicy, String> {
    match value {
        "keyword-top" => Ok(ChatMemoryRetrievalPolicy::KeywordTop),
        "recency-balanced" => Ok(ChatMemoryRetrievalPolicy::RecencyBalanced),
        "hybrid-semantic" => Ok(ChatMemoryRetrievalPolicy::HybridSemantic),
        _ => Err(format!(
            "Unknown retrieval policy: {}. Expected keyword-top, recency-balanced, or hybrid-semantic",
            value
        )),
    }
}

fn usage() -> String {
    [
        "Usage:",
        "  cargo run --bin chat_memory_bench --no-default-features -- --dry-run",
        "  cargo run --bin chat_memory_bench --features local-llm -- --model ../Models/gemma-4-E4B-it-Q4_K_M.gguf --model-id gemma-4-e4b-it-q4km",
        "",
        "Options:",
        "  --fixtures <path>          Chat memory fixture manifest JSON",
        "  --model <path>             Local GGUF file to evaluate",
        "  --model-id <id>            Candidate id for reporting",
        "  --out <dir>                Result directory",
        "  --case <id>                Run one case only",
        "  --context-tokens <n>       llama.cpp context size (default: 8192)",
        "  --max-output-tokens <n>    Maximum generated tokens per case (default: 320)",
        "  --mode <mode>              full-loop, oracle-context, or retrieval-only (default: full-loop)",
        "  --run-label <label>        Run label for comparison reports (default: baseline)",
        "  --suite-version <version>  Suite version for fair comparison checks (default: 2026-05-18)",
        "  --prompt-variant <name>    Prompt variant label (default: current)",
        "  --retrieval-policy <name>  keyword-top, recency-balanced, or hybrid-semantic (default: recency-balanced)",
        "  --n-gpu-layers <n>         llama.cpp GPU layer offload count (default: 999)",
        "  --dry-run                  Validate fixtures and retrieval without loading a model",
    ]
    .join("\n")
}

fn run_retrieval_only(
    config: CliConfig,
    fixture_count: usize,
    selected_cases: Vec<ChatMemoryBenchCase>,
) -> Result<(), String> {
    let run_dir = prepare_run_dir(&config)?;
    let case_dir = run_dir.join("cases");
    std::fs::create_dir_all(&case_dir)
        .map_err(|e| format!("Failed to create case output directory: {}", e))?;

    let mut case_artifacts = Vec::new();
    for case in selected_cases {
        let context = build_chat_memory_context_for_mode_and_policy(
            &case,
            config.mode.context_mode(),
            config.retrieval_policy,
        );
        let score = score_chat_memory_retrieval(&case, &context);
        println!(
            "{}: {} recall={:.2} stale_sources={}",
            case.id,
            if score.passed { "PASS" } else { "FAIL" },
            score.required_source_recall,
            score.stale_source_count
        );

        let stem = safe_file_segment(&format!("{}-{}", case.id, config.mode.id()));
        let context_file = case_dir.join(format!("{}.context.txt", stem));
        std::fs::write(&context_file, &context.context)
            .map_err(|e| format!("Failed to write context file: {}", e))?;

        case_artifacts.push(ChatMemoryRetrievalCaseRunArtifact {
            case_id: case.id,
            title: case.title,
            question: case.question,
            score,
            sources: context.sources,
            context_file: context_file.to_string_lossy().to_string(),
        });
    }

    let summary = build_retrieval_run_artifact(&config, fixture_count, case_artifacts);
    let summary_json = serde_json::to_string_pretty(&summary)
        .map_err(|e| format!("Failed to serialize retrieval summary: {}", e))?;
    std::fs::write(run_dir.join("summary.json"), summary_json)
        .map_err(|e| format!("Failed to write summary.json: {}", e))?;
    std::fs::write(
        run_dir.join("summary.md"),
        render_retrieval_markdown_summary(&summary),
    )
    .map_err(|e| format!("Failed to write summary.md: {}", e))?;

    println!(
        "Chat memory retrieval benchmark complete: {}",
        run_dir.display()
    );
    Ok(())
}

#[cfg(feature = "local-llm")]
fn run_generation(
    config: CliConfig,
    fixture_count: usize,
    selected_cases: Vec<ChatMemoryBenchCase>,
) -> Result<(), String> {
    let model_path = PathBuf::from(&config.model_path);
    if !model_path.exists() {
        return Err(format!("Model file not found: {}", model_path.display()));
    }

    let run_dir = prepare_run_dir(&config)?;
    let case_dir = run_dir.join("cases");
    std::fs::create_dir_all(&case_dir)
        .map_err(|e| format!("Failed to create case output directory: {}", e))?;

    println!("Loading model: {}", model_path.display());
    let backend =
        LlamaBackend::init().map_err(|e| format!("Failed to init llama backend: {}", e))?;
    let model_params = LlamaModelParams::default().with_n_gpu_layers(config.n_gpu_layers);
    let model = LlamaModel::load_from_file(&backend, &model_path, &model_params)
        .map_err(|e| format!("Failed to load model {}: {}", model_path.display(), e))?;

    // Mirror the live app: 12B-class models get the complete-answers prompt.
    let workstation_model = model_path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase().contains("12b"))
        .unwrap_or(false);

    let mut case_artifacts = Vec::new();
    for case in selected_cases {
        println!("Running {}", case.id);
        let context = build_chat_memory_context_for_mode_and_policy(
            &case,
            config.mode.context_mode(),
            config.retrieval_policy,
        );
        let (system, user) = mindcap_lib::chat_memory_bench::compose_chat_memory_prompt_for_tier(
            &case.question,
            &context.context,
            workstation_model,
        );
        let prompt = format_gemma_prompt(&system, &user);
        let generation = generate_text(
            &model,
            &backend,
            &prompt,
            config.max_output_tokens,
            0.3,
            config.context_tokens,
        )?;
        let score = score_chat_memory_output(&case, &generation.text, &context.sources);
        println!(
            "{}: {} score={:.2} gen={}ms",
            case.id,
            if score.passed { "PASS" } else { "FAIL" },
            score.score,
            generation.metrics.generation_ms
        );

        let stem = safe_file_segment(&format!("{}-{}", case.id, config.mode.id()));
        let prompt_file = case_dir.join(format!("{}.prompt.txt", stem));
        let output_file = case_dir.join(format!("{}.output.md", stem));
        std::fs::write(&prompt_file, prompt)
            .map_err(|e| format!("Failed to write prompt file: {}", e))?;
        std::fs::write(&output_file, &generation.text)
            .map_err(|e| format!("Failed to write output file: {}", e))?;

        case_artifacts.push(ChatMemoryCaseRunArtifact {
            case_id: case.id,
            title: case.title,
            question: case.question,
            score,
            sources: context.sources,
            metrics: generation.metrics,
            prompt_file: prompt_file.to_string_lossy().to_string(),
            output_file: output_file.to_string_lossy().to_string(),
        });
    }

    let summary = build_run_artifact(&config, &model_path, fixture_count, case_artifacts);
    let summary_json = serde_json::to_string_pretty(&summary)
        .map_err(|e| format!("Failed to serialize summary: {}", e))?;
    std::fs::write(run_dir.join("summary.json"), summary_json)
        .map_err(|e| format!("Failed to write summary.json: {}", e))?;
    std::fs::write(
        run_dir.join("summary.md"),
        render_markdown_summary(&summary),
    )
    .map_err(|e| format!("Failed to write summary.md: {}", e))?;

    println!("Chat memory benchmark complete: {}", run_dir.display());
    Ok(())
}

#[cfg(not(feature = "local-llm"))]
fn run_generation(
    _config: CliConfig,
    _fixture_count: usize,
    _selected_cases: Vec<ChatMemoryBenchCase>,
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

#[cfg(feature = "local-llm")]
fn format_gemma_prompt(system: &str, user: &str) -> String {
    format!(
        "<start_of_turn>user\n{}\n\n{}<end_of_turn>\n<start_of_turn>model\n",
        system, user
    )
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

fn build_metadata(config: &CliConfig, model_path: String) -> BenchmarkRunMetadata {
    build_run_metadata(BenchmarkRunMetadataInput {
        suite_id: "chat-memory".to_string(),
        suite_version: config.suite_version.clone(),
        run_label: config.run_label.clone(),
        model_id: config.model_id.clone(),
        model_path,
        run_mode: config.mode.id().to_string(),
        prompt_variant: config.prompt_variant.clone(),
        context_tokens: config.context_tokens,
        max_output_tokens: config.max_output_tokens,
        n_gpu_layers: config.n_gpu_layers,
        hardware: detect_nvidia_smi_hardware(),
    })
}

fn build_retrieval_run_artifact(
    config: &CliConfig,
    fixture_count: usize,
    cases: Vec<ChatMemoryRetrievalCaseRunArtifact>,
) -> ChatMemoryRetrievalRunArtifact {
    let run_count = cases.len();
    let passed_count = cases.iter().filter(|case| case.score.passed).count();
    let average_required_source_recall = if cases.is_empty() {
        0.0
    } else {
        cases
            .iter()
            .map(|case| case.score.required_source_recall)
            .sum::<f32>()
            / cases.len() as f32
    };
    let stale_source_count = cases
        .iter()
        .map(|case| case.score.stale_source_count)
        .sum::<usize>();

    ChatMemoryRetrievalRunArtifact {
        generated_at: chrono::Local::now().to_rfc3339(),
        metadata: build_metadata(config, config.model_path.clone()),
        retrieval_policy: config.retrieval_policy.id().to_string(),
        fixture_count,
        run_count,
        passed_count,
        average_required_source_recall,
        stale_source_count,
        cases,
    }
}

fn render_retrieval_markdown_summary(summary: &ChatMemoryRetrievalRunArtifact) -> String {
    let mut markdown = String::new();
    markdown.push_str("# MindCap Chat Memory Retrieval Benchmark\n\n");
    markdown.push_str(&format!("Model: `{}`\n\n", summary.metadata.model_id));
    markdown.push_str(&format!("Mode: `{}`\n\n", summary.metadata.run_mode));
    markdown.push_str(&format!(
        "Retrieval policy: `{}`\n\n",
        summary.retrieval_policy
    ));
    markdown.push_str(&format!(
        "Runs: {} | Passed: {} | Avg source recall: {:.2} | Stale sources: {}\n\n",
        summary.run_count,
        summary.passed_count,
        summary.average_required_source_recall,
        summary.stale_source_count
    ));
    markdown.push_str("| Case | Passed | Source recall | Stale sources | Context chars |\n");
    markdown.push_str("|---|---:|---:|---:|---:|\n");
    for case in &summary.cases {
        markdown.push_str(&format!(
            "| {} | {} | {:.2} | {} | {} |\n",
            case.case_id,
            case.score.passed,
            case.score.required_source_recall,
            case.score.stale_source_count,
            case.score.context_chars
        ));
    }
    markdown.push_str("\n## Retrieval Failures\n\n");
    for case in &summary.cases {
        if case.score.passed {
            continue;
        }
        markdown.push_str(&format!("### {}\n\n", case.case_id));
        for failed in &case.score.failed_checks {
            markdown.push_str(&format!("- {}\n", failed));
        }
        markdown.push('\n');
    }
    markdown
}

#[cfg(feature = "local-llm")]
fn build_run_artifact(
    config: &CliConfig,
    model_path: &Path,
    fixture_count: usize,
    cases: Vec<ChatMemoryCaseRunArtifact>,
) -> ChatMemoryRunArtifact {
    let run_count = cases.len();
    let passed_count = cases.iter().filter(|case| case.score.passed).count();
    let average_score = if cases.is_empty() {
        0.0
    } else {
        cases.iter().map(|case| case.score.score).sum::<f32>() / cases.len() as f32
    };

    ChatMemoryRunArtifact {
        generated_at: chrono::Local::now().to_rfc3339(),
        metadata: build_metadata(config, model_path.to_string_lossy().to_string()),
        retrieval_policy: config.retrieval_policy.id().to_string(),
        model_id: config.model_id.clone(),
        model_path: model_path.to_string_lossy().to_string(),
        mode: config.mode.id().to_string(),
        fixture_count,
        run_count,
        passed_count,
        average_score,
        cases,
    }
}

#[cfg(feature = "local-llm")]
fn render_markdown_summary(summary: &ChatMemoryRunArtifact) -> String {
    let mut markdown = String::new();
    markdown.push_str("# MindCap Chat Memory Benchmark\n\n");
    markdown.push_str(&format!("Model: `{}`\n\n", summary.model_id));
    markdown.push_str(&format!("Mode: `{}`\n\n", summary.mode));
    markdown.push_str(&format!(
        "Retrieval policy: `{}`\n\n",
        summary.retrieval_policy
    ));
    markdown.push_str(&format!(
        "Runs: {} | Passed: {} | Average score: {:.2}\n\n",
        summary.run_count, summary.passed_count, summary.average_score
    ));
    markdown.push_str("| Case | Passed | Score | Gen ms | Tok/s |\n");
    markdown.push_str("|---|---:|---:|---:|---:|\n");
    for case in &summary.cases {
        markdown.push_str(&format!(
            "| {} | {} | {:.2} | {} | {:.2} |\n",
            case.case_id,
            case.score.passed,
            case.score.score,
            case.metrics.generation_ms,
            case.metrics.tokens_per_second
        ));
    }
    markdown.push_str("\n## Failures\n\n");
    for case in &summary.cases {
        if case.score.passed {
            continue;
        }
        markdown.push_str(&format!(
            "### {} ({:.2})\n\n",
            case.case_id, case.score.score
        ));
        for failed in &case.score.failed_checks {
            markdown.push_str(&format!("- {}\n", failed));
        }
        markdown.push('\n');
    }
    markdown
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
    fn parse_args_accepts_dry_run_fixture_validation() {
        let config = parse_args_from([
            "chat_memory_bench",
            "--fixtures",
            "../benchmarks/chat-memory/fixtures/manifest.json",
            "--case",
            "ambiguous-onboarding-blocker",
            "--dry-run",
        ])
        .expect("args should parse");

        assert_eq!(
            config.fixtures_path,
            "../benchmarks/chat-memory/fixtures/manifest.json"
        );
        assert_eq!(
            config.case_filter,
            Some("ambiguous-onboarding-blocker".to_string())
        );
        assert!(config.dry_run);
    }

    #[test]
    fn parse_args_accepts_oracle_context_mode() {
        let config =
            parse_args_from(["chat_memory_bench", "--mode", "oracle-context", "--dry-run"])
                .expect("args should parse");

        assert_eq!(config.mode, ChatMemoryRunMode::OracleContext);
        assert!(config.dry_run);
    }

    #[test]
    fn parse_args_accepts_retrieval_only_without_model() {
        let config = parse_args_from([
            "chat_memory_bench",
            "--mode",
            "retrieval-only",
            "--run-label",
            "baseline",
            "--suite-version",
            "2026-05-18",
            "--prompt-variant",
            "current",
        ])
        .expect("retrieval-only should not require a model");

        assert_eq!(config.mode, ChatMemoryRunMode::RetrievalOnly);
        assert_eq!(config.model_id, "manifest-only");
        assert_eq!(config.run_label, "baseline");
        assert_eq!(config.suite_version, "2026-05-18");
        assert_eq!(config.prompt_variant, "current");
    }

    #[test]
    fn parse_args_accepts_recency_balanced_retrieval_policy() {
        let config = parse_args_from([
            "chat_memory_bench",
            "--mode",
            "retrieval-only",
            "--retrieval-policy",
            "recency-balanced",
        ])
        .expect("args should parse");

        assert_eq!(
            config.retrieval_policy,
            ChatMemoryRetrievalPolicy::RecencyBalanced
        );
    }

    #[test]
    fn parse_args_accepts_hybrid_semantic_retrieval_policy() {
        let config = parse_args_from([
            "chat_memory_bench",
            "--mode",
            "retrieval-only",
            "--retrieval-policy",
            "hybrid-semantic",
        ])
        .expect("args should parse");

        assert_eq!(
            config.retrieval_policy,
            ChatMemoryRetrievalPolicy::HybridSemantic
        );
    }

    #[test]
    fn parse_args_rejects_missing_model_for_generation() {
        let error = parse_args_from(["chat_memory_bench", "--model-id", "gemma"]).unwrap_err();

        assert!(error.contains("--model"));
    }

    #[test]
    fn safe_file_segment_removes_unsafe_path_characters() {
        assert_eq!(
            safe_file_segment("chat/memory:stale decision"),
            "chat-memory-stale-decision"
        );
    }
}
