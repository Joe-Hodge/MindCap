use serde::{Deserialize, Serialize};
use sysinfo::System;

#[derive(Debug, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub os: String,
    pub architecture: String,
    pub total_ram_gb: f64,
    pub gpu_name: String,
    pub gpu_vram_gb: f64,
    pub recommended_llm: String,
    pub recommended_stt_model: String,
}

#[tauri::command]
pub async fn get_hardware_profile() -> Result<HardwareProfile, String> {
    let mut sys = System::new_all();
    sys.refresh_all();

    let total_ram_gb = sys.total_memory() as f64 / 1024.0 / 1024.0 / 1024.0;

    // The sysinfo crate returns Apple architecture as "aarch64", which handles Apple Silicon
    let architecture = System::cpu_arch().unwrap_or_else(|| "Unknown".to_string());
    let os = System::name().unwrap_or_else(|| "Unknown".to_string());

    // Windows WMI query for dedicated GPU
    #[cfg(target_os = "windows")]
    let (gpu_name, gpu_vram_gb) = get_windows_gpu_info();

    // Mac Unified Memory / Fallback
    #[cfg(not(target_os = "windows"))]
    let (gpu_name, gpu_vram_gb) = {
        let is_apple_silicon = architecture == "aarch64";
        if is_apple_silicon {
            ("Apple Silicon Unified GPU".to_string(), total_ram_gb)
        } else {
            ("Unknown/Intel GPU".to_string(), 0.0)
        }
    };

    let (recommended_llm, recommended_stt_model) =
        calculate_recommended_models(total_ram_gb, gpu_vram_gb, &architecture, &os);

    Ok(HardwareProfile {
        os,
        architecture,
        total_ram_gb,
        gpu_name,
        gpu_vram_gb,
        recommended_llm,
        recommended_stt_model,
    })
}

#[cfg(target_os = "windows")]
fn get_windows_gpu_info() -> (String, f64) {
    use serde::Deserialize;
    use wmi::{COMLibrary, WMIConnection};

    #[derive(Deserialize, Debug)]
    #[serde(rename = "Win32_VideoController")]
    #[allow(non_snake_case)]
    struct Win32VideoController {
        Name: String,
        AdapterRAM: Option<u64>,
    }

    match COMLibrary::new() {
        Ok(com_con) => match WMIConnection::new(com_con) {
            Ok(wmi_con) => {
                let results: Result<Vec<Win32VideoController>, _> =
                    wmi_con.raw_query("SELECT Name, AdapterRAM FROM Win32_VideoController");

                if let Ok(controllers) = results {
                    let mut best_name = "Integrated Graphics".to_string();
                    let mut best_vram = 0.0;

                    for ctrl in controllers {
                        if let Some(ram) = ctrl.AdapterRAM {
                            let vram_gb = ram as f64 / 1024.0 / 1024.0 / 1024.0;
                            if vram_gb > best_vram {
                                best_vram = vram_gb;
                                best_name = ctrl.Name.clone();
                            }
                        }
                    }
                    return (best_name, best_vram);
                }
            }
            Err(e) => {
                log::error!("WMI Connection Error: {}", e);
            }
        },
        Err(e) => {
            log::error!("COM Library Error: {}", e);
        }
    }
    ("Fallback GPU".to_string(), 0.0)
}

fn calculate_recommended_models(
    total_ram_gb: f64,
    gpu_vram_gb: f64,
    arch: &str,
    os: &str,
) -> (String, String) {
    // LLM inference runs through native llama-cpp-2 GGUF models.
    // STT is handled separately by sherpa-onnx (Cohere Transcribe / Zipformer)
    let is_mac_unified = arch == "aarch64" && os.contains("Mac");

    // Enthusiast / Ultra — can run the larger 4B variant
    if (is_mac_unified || gpu_vram_gb >= 11.0) && total_ram_gb >= 28.0 {
        return (
            "gemma-4-E4B-it-Q4_K_M.gguf".to_string(),
            "sherpa-onnx".to_string(),
        );
    }

    // High-End
    if (is_mac_unified || gpu_vram_gb >= 7.5) && total_ram_gb >= 15.0 {
        return (
            "gemma-4-E4B-it-Q4_K_M.gguf".to_string(),
            "sherpa-onnx".to_string(),
        );
    }

    // Mid-Range and below — use the efficient 2B variant
    (
        "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf".to_string(),
        "sherpa-onnx".to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_enthusiast_tier_windows() {
        let (llm, _) = calculate_recommended_models(32.0, 12.0, "x86_64", "Windows");
        assert_eq!(llm, "gemma-4-E4B-it-Q4_K_M.gguf");
    }

    #[test]
    fn test_enthusiast_tier_mac_unified() {
        let (llm, _) = calculate_recommended_models(32.0, 0.0, "aarch64", "Mac OS");
        assert_eq!(llm, "gemma-4-E4B-it-Q4_K_M.gguf");
    }

    #[test]
    fn test_high_end_tier_windows() {
        let (llm, _) = calculate_recommended_models(16.0, 8.0, "x86_64", "Windows");
        assert_eq!(llm, "gemma-4-E4B-it-Q4_K_M.gguf");
    }

    #[test]
    fn test_mid_range_tier_windows_no_vram() {
        let (llm, _) = calculate_recommended_models(16.0, 0.0, "x86_64", "Windows");
        assert_eq!(llm, "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf");
    }

    #[test]
    fn test_low_end_tier_fallback() {
        let (llm, _) = calculate_recommended_models(7.9, 0.0, "x86_64", "Windows");
        assert_eq!(llm, "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf");
    }
}
