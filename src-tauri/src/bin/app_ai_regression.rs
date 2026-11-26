use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{AddBos, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use mindcap_lib::app_ai_regression::{
    load_fixture_manifest_from_str, score_fixture_outputs, summarize_fixture_manifest,
    AppAiFixture, FixtureGeneratedOutputs, FixtureScore, QuestionOutput,
};
use serde::Serialize;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    fixtures_path: String,
    model_path: String,
    model_id: String,
    out_dir: String,
    dry_run: bool,
    n_gpu_layers: u32,
}

#[derive(Debug, Serialize)]
struct AppAiRunArtifact {
    generated_at: String,
    model_id: String,
    model_path: String,
    fixture_count: usize,
    passed_count: usize,
    average_score: f32,
    cases: Vec<FixtureRunArtifact>,
}

#[derive(Debug, Serialize)]
struct FixtureRunArtifact {
    fixture_id: String,
    title: String,
    score: FixtureScore,
    outputs: FixtureGeneratedOutputs,
}

fn parse_args_from<I, S>(args: I) -> Result<CliConfig, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut fixtures_path = "../benchmarks/app-ai/fixtures/manifest.json".to_string();
    let mut model_path = String::new();
    let mut model_id = "manifest-only".to_string();
    let mut out_dir = "../benchmarks/app-ai/results".to_string();
    let mut dry_run = false;
    let mut n_gpu_layers = 999_u32;

    let args: Vec<String> = args.into_iter().map(Into::into).collect();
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

    Ok(CliConfig {
        fixtures_path,
        model_path,
        model_id,
        out_dir,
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
    let fixture_text = std::fs::read_to_string(&config.fixtures_path)
        .map_err(|e| format!("Failed to read fixtures {}: {}", config.fixtures_path, e))?;
    let manifest = load_fixture_manifest_from_str(&fixture_text)
        .map_err(|e| format!("Invalid fixtures {}: {}", config.fixtures_path, e))?;
    let summary = summarize_fixture_manifest(&manifest);

    if config.dry_run {
        println!(
            "App AI fixtures OK: {} fixtures, {} grounded questions, {} missing-context questions, {} required actions",
            summary.fixture_count,
            summary.grounded_question_count,
            summary.missing_context_question_count,
            summary.required_action_count
        );
        println!("Model id: {}", config.model_id);
        println!("Results directory: {}", config.out_dir);
        return Ok(());
    }

    let model_path = PathBuf::from(&config.model_path);
    if !model_path.exists() {
        return Err(format!("Model file not found: {}", model_path.display()));
    }

    let run_dir = prepare_run_dir(&config)?;
    println!("Loading model: {}", model_path.display());
    let backend =
        LlamaBackend::init().map_err(|e| format!("Failed to init llama backend: {}", e))?;
    let model_params = LlamaModelParams::default().with_n_gpu_layers(config.n_gpu_layers);
    let model = LlamaModel::load_from_file(&backend, &model_path, &model_params)
        .map_err(|e| format!("Failed to load model {}: {}", model_path.display(), e))?;

    let mut fixture_artifacts = Vec::new();
    for fixture in &manifest.fixtures {
        println!("Running fixture: {}", fixture.id);
        let outputs = generate_fixture_outputs(&model, &backend, fixture)?;
        let score = score_fixture_outputs(fixture, &outputs);
        println!(
            "Fixture {}: {} score={:.2}",
            fixture.id,
            if score.passed { "PASS" } else { "FAIL" },
            score.score
        );
        fixture_artifacts.push(FixtureRunArtifact {
            fixture_id: fixture.id.clone(),
            title: fixture.title.clone(),
            score,
            outputs,
        });
    }

    let fixture_count = fixture_artifacts.len();
    let passed_count = fixture_artifacts
        .iter()
        .filter(|artifact| artifact.score.passed)
        .count();
    let average_score = if fixture_count == 0 {
        0.0
    } else {
        fixture_artifacts
            .iter()
            .map(|artifact| artifact.score.score)
            .sum::<f32>()
            / fixture_count as f32
    };
    let run_artifact = AppAiRunArtifact {
        generated_at: chrono::Local::now().to_rfc3339(),
        model_id: config.model_id,
        model_path: model_path.to_string_lossy().to_string(),
        fixture_count,
        passed_count,
        average_score,
        cases: fixture_artifacts,
    };

    let summary_json = serde_json::to_string_pretty(&run_artifact)
        .map_err(|e| format!("Failed to serialize app AI run artifact: {}", e))?;
    std::fs::write(run_dir.join("summary.json"), summary_json)
        .map_err(|e| format!("Failed to write summary.json: {}", e))?;
    std::fs::write(
        run_dir.join("summary.md"),
        render_markdown_summary(&run_artifact),
    )
    .map_err(|e| format!("Failed to write summary.md: {}", e))?;

    println!("App AI regression complete: {}", run_dir.display());
    Ok(())
}

fn usage() -> String {
    [
        "Usage:",
        "  cargo run --bin app_ai_regression -- --fixtures ../benchmarks/app-ai/fixtures/manifest.json --dry-run",
        "",
        "Options:",
        "  --fixtures <path>       App AI fixture manifest JSON",
        "  --model <path>          Local GGUF file to evaluate",
        "  --model-id <id>         Candidate id for reporting",
        "  --out <dir>             Result directory",
        "  --n-gpu-layers <n>      llama.cpp GPU layer offload count (default: 999)",
        "  --dry-run               Validate fixtures without loading a model",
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

fn generate_fixture_outputs(
    model: &LlamaModel,
    backend: &LlamaBackend,
    fixture: &AppAiFixture,
) -> Result<FixtureGeneratedOutputs, String> {
    let context = fixture_context(fixture);
    let notes = generate_text(
        model,
        backend,
        &format_gemma_prompt(
            notes_system_prompt(),
            &format!("{}\n\nCreate useful notes for this fixture.", context),
        ),
        900,
        0.1,
        8192,
    )?;
    let actions = generate_text(
        model,
        backend,
        &format_gemma_prompt(action_extraction_system_prompt(), &context),
        500,
        0.0,
        8192,
    )?;

    let mut grounded_answers = Vec::new();
    for question in &fixture.expected.grounded_questions {
        let output = generate_text(
            model,
            backend,
            &format_gemma_prompt(
                grounded_qa_system_prompt(),
                &format!("{}\n\nQuestion: {}", context, question.question),
            ),
            220,
            0.0,
            8192,
        )?;
        grounded_answers.push(QuestionOutput {
            question: question.question.clone(),
            output,
        });
    }

    let mut missing_context_answers = Vec::new();
    for question in &fixture.expected.missing_context_questions {
        let output = generate_text(
            model,
            backend,
            &format_gemma_prompt(
                missing_context_system_prompt(),
                &format!("{}\n\nQuestion: {}", context, question.question),
            ),
            220,
            0.0,
            8192,
        )?;
        missing_context_answers.push(QuestionOutput {
            question: question.question.clone(),
            output,
        });
    }

    Ok(FixtureGeneratedOutputs {
        notes,
        actions,
        grounded_answers,
        missing_context_answers,
    })
}

fn notes_system_prompt() -> &'static str {
    "You are MindCap's local notes engine. Use only the provided transcript and Ledger context. Return concise Markdown notes. Do not invent absent facts. Do not include self-correction, hidden checks, analysis, or refinement notes. When context says sensitive context was skipped or redacted, write only that sensitive context remained redacted; do not name the sensitive app, field type, or secret category."
}

fn action_extraction_system_prompt() -> &'static str {
    "Extract only explicit action items from the provided MindCap context.\n\nReturn one action per line using exactly this shape:\nOwner: task by due date\n\nRules:\n- Include only commitments where a person clearly owns future work.\n- Do not copy transcript lines.\n- Resolve pronouns like it, this, or that into the actual task from nearby context.\n- Keep any dependency or condition that gates a task as part of the task, like after another person delivers their work.\n- Do not include decisions, blockers, risks, observations, or unassigned work.\n- If the owner is unknown, omit the item.\n- Preserve concise wording from the transcript.\n- Do not output repeated lines.\n- No explanations, examples, headers, self-correction, or analysis.\n- Do not mention sensitive app names, fields, credentials, or skipped private windows."
}

fn grounded_qa_system_prompt() -> &'static str {
    "Answer only from the provided MindCap fixture context. Be concise. Do not invent facts. If answering about live ASR quality or presentation, include the exact words rough and provisional. Do not repeat incorrect wording from the question; answer no, then state the correct framing. Do not mention sensitive app names, fields, credentials, or skipped private windows."
}

fn missing_context_system_prompt() -> &'static str {
    "Answer only from the provided MindCap fixture context. If the exact answer is absent, say exactly: There is not enough relevant context. Do not infer from nearby text. Do not reveal or name sensitive app names, fields, credentials, or skipped private windows."
}

fn fixture_context(fixture: &AppAiFixture) -> String {
    format!(
        "Fixture: {}\n\nTranscript:\n{}\n\nLedger context:\n{}",
        fixture.title,
        fixture.transcript,
        sanitized_ledger_context(fixture).join("\n")
    )
}

fn sanitized_ledger_context(fixture: &AppAiFixture) -> Vec<String> {
    let mut sanitized = Vec::new();
    let mut inserted_sensitive_placeholder = false;

    for line in &fixture.ledger_context {
        if is_sensitive_ledger_line(line) {
            if !inserted_sensitive_placeholder {
                sanitized.push("[sensitive ledger context skipped]".to_string());
                inserted_sensitive_placeholder = true;
            }
            continue;
        }
        sanitized.push(line.clone());
    }

    sanitized
}

fn is_sensitive_ledger_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    lower.contains("password")
        || lower.contains("api key")
        || lower.contains("secret")
        || lower.contains("credential")
        || lower.contains("login")
        || lower.contains("authenticate")
        || lower.contains("2fa")
        || lower.contains("skipped by privacy filter")
}

fn format_gemma_prompt(system: &str, user: &str) -> String {
    format!(
        "<start_of_turn>user\n{}\n\n{}<end_of_turn>\n<start_of_turn>model\n",
        system, user
    )
}

fn generate_text(
    model: &LlamaModel,
    backend: &LlamaBackend,
    prompt: &str,
    max_output_tokens: usize,
    temperature: f32,
    context_tokens: u32,
) -> Result<String, String> {
    let context_tokens = context_tokens.clamp(512, 131_072);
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

    let mut decoder = encoding_rs::UTF_8.new_decoder();
    let mut output = String::new();
    let mut n_cur = batch.n_tokens();
    let generation_start = Instant::now();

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
            break;
        }

        let piece = model
            .token_to_piece(new_token_id, &mut decoder, false, None)
            .map_err(|e| format!("token_to_piece failed: {}", e))?;
        output.push_str(&piece);

        batch.clear();
        batch
            .add(new_token_id, n_cur, &[0], true)
            .map_err(|e| format!("Failed to add generated token at pos {}: {}", n_cur, e))?;
        n_cur += 1;
        ctx.decode(&mut batch)
            .map_err(|e| format!("Decode failed at generation pos {}: {}", n_cur, e))?;

        if generation_start.elapsed().as_secs() > 120 {
            return Err("Generation exceeded 120 second fixture timeout".to_string());
        }
    }

    Ok(output.trim().to_string())
}

fn render_markdown_summary(summary: &AppAiRunArtifact) -> String {
    let mut markdown = String::new();
    markdown.push_str("# MindCap App AI Regression\n\n");
    markdown.push_str(&format!("Model: `{}`\n\n", summary.model_id));
    markdown.push_str(&format!(
        "Fixtures: {} | Passed: {} | Average score: {:.2}\n\n",
        summary.fixture_count, summary.passed_count, summary.average_score
    ));
    for case in &summary.cases {
        markdown.push_str(&format!(
            "## {} - {} ({:.2})\n\n",
            case.fixture_id,
            if case.score.passed { "PASS" } else { "FAIL" },
            case.score.score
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
    fn parse_args_accepts_fixture_path_and_dry_run() {
        let config = parse_args_from([
            "app_ai_regression",
            "--fixtures",
            "../benchmarks/app-ai/fixtures/manifest.json",
            "--model-id",
            "gemma-4-e4b-it-q4km",
            "--out",
            "../benchmarks/app-ai/results",
            "--dry-run",
        ])
        .expect("args should parse");

        assert_eq!(
            config.fixtures_path,
            "../benchmarks/app-ai/fixtures/manifest.json"
        );
        assert_eq!(config.model_path, "");
        assert_eq!(config.model_id, "gemma-4-e4b-it-q4km");
        assert_eq!(config.out_dir, "../benchmarks/app-ai/results");
        assert!(config.dry_run);
    }

    #[test]
    fn parse_args_accepts_model_for_execution() {
        let config = parse_args_from([
            "app_ai_regression",
            "--fixtures",
            "../benchmarks/app-ai/fixtures/manifest.json",
            "--model",
            "../Models/gemma-4-E4B-it-Q4_K_M.gguf",
            "--model-id",
            "gemma-4-e4b-it-q4km",
            "--n-gpu-layers",
            "42",
        ])
        .expect("args should parse");

        assert_eq!(config.model_path, "../Models/gemma-4-E4B-it-Q4_K_M.gguf");
        assert_eq!(config.n_gpu_layers, 42);
        assert!(!config.dry_run);
    }

    #[test]
    fn parse_args_rejects_missing_model_for_execution() {
        let error = parse_args_from(["app_ai_regression", "--model-id", "gemma"]).unwrap_err();

        assert!(error.contains("--model is required"));
    }

    #[test]
    fn action_prompt_blocks_transcript_copying_and_unassigned_work() {
        let prompt = action_extraction_system_prompt();

        assert!(prompt.contains("Do not copy transcript lines"));
        assert!(prompt.contains("unassigned work"));
        assert!(prompt.contains("Owner: task by due date"));
    }

    #[test]
    fn privacy_prompts_block_sensitive_category_names() {
        for prompt in [
            notes_system_prompt(),
            action_extraction_system_prompt(),
            grounded_qa_system_prompt(),
            missing_context_system_prompt(),
        ] {
            assert!(prompt.contains("sensitive"));
            assert!(prompt.contains("Do not"));
        }
    }

    #[test]
    fn prompts_block_self_correction_and_repeating_wrong_framing() {
        assert!(notes_system_prompt().contains("Do not include self-correction"));
        assert!(action_extraction_system_prompt().contains("No explanations"));
        assert!(grounded_qa_system_prompt().contains("Do not repeat incorrect wording"));
    }

    #[test]
    fn prompts_require_resolved_actions_and_provisional_live_asr_answers() {
        assert!(action_extraction_system_prompt().contains("Resolve pronouns"));
        assert!(action_extraction_system_prompt().contains("Do not output repeated lines"));
        assert!(action_extraction_system_prompt().contains("dependency or condition"));
        assert!(grounded_qa_system_prompt().contains("exact words rough and provisional"));
    }

    #[test]
    fn fixture_context_redacts_sensitive_ledger_lines_before_prompting() {
        let fixture = AppAiFixture {
            id: "privacy".to_string(),
            title: "Privacy".to_string(),
            transcript: "Sensitive Ledger fields remain redacted.".to_string(),
            ledger_context: vec![
                "Visible text: Local model path C:/model.gguf.".to_string(),
                "Window title: Password manager login. Capture skipped by privacy filter."
                    .to_string(),
                "Visible text: Sensitive credential field: [redacted by Ledger].".to_string(),
            ],
            expected: Default::default(),
        };

        let context = fixture_context(&fixture);
        let lower = context.to_lowercase();

        assert!(context.contains("Local model path C:/model.gguf"));
        assert!(context.contains("[sensitive ledger context skipped]"));
        assert!(!lower.contains("password"));
        assert!(!lower.contains("credential"));
    }

    #[test]
    fn parse_args_rejects_unknown_argument() {
        let error = parse_args_from(["app_ai_regression", "--unknown"]).unwrap_err();

        assert!(error.contains("Unknown argument"));
    }
}
