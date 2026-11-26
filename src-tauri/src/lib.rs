// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
pub mod app_ai_regression;
pub mod asr_bench;
pub mod asr_experience;
pub mod bench_harness;
pub mod catchup_bench;
pub mod chat_endurance_bench;
pub mod chat_memory_bench;
pub mod model_registry;
pub mod text_sanitize;

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![greet])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
