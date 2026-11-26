use anyhow::Result;
use std::sync::LazyLock;
use tokio::sync::Mutex as AsyncMutex;
use crate::AppState;

// Global lock to serialize GPU tasks (ASR vs. LLM)
static GPU_LOCK: LazyLock<AsyncMutex<()>> = LazyLock::new(|| AsyncMutex::new(()));

#[derive(serde::Serialize, Debug, Clone)]
pub struct VramInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub source: String,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

#[cfg(target_os = "windows")]
type FnNvmlInit = unsafe extern "C" fn() -> i32;
#[cfg(target_os = "windows")]
type FnNvmlShutdown = unsafe extern "C" fn() -> i32;
#[cfg(target_os = "windows")]
type FnNvmlDeviceGetHandleByIndex = unsafe extern "C" fn(index: u32, device: *mut *mut std::os::raw::c_void) -> i32;
#[cfg(target_os = "windows")]
type FnNvmlDeviceGetMemoryInfo = unsafe extern "C" fn(device: *mut std::os::raw::c_void, memory: *mut NvmlMemory) -> i32;

#[cfg(target_os = "windows")]
fn query_nvml_vram() -> Option<(u64, u64)> {
    let lib = unsafe { libloading::Library::new("nvml.dll") }
        .or_else(|_| unsafe { libloading::Library::new("C:\\Windows\\System32\\nvml.dll") })
        .or_else(|_| unsafe { libloading::Library::new("C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll") })
        .ok()?;

    unsafe {
        let init: FnNvmlInit = *lib.get(b"nvmlInit_v2\0").ok()?;
        let shutdown: FnNvmlShutdown = *lib.get(b"nvmlShutdown\0").ok()?;
        let get_handle: FnNvmlDeviceGetHandleByIndex = *lib.get(b"nvmlDeviceGetHandleByIndex_v2\0").ok()?;
        let get_mem: FnNvmlDeviceGetMemoryInfo = *lib.get(b"nvmlDeviceGetMemoryInfo\0").ok()?;

        if init() != 0 {
            return None;
        }

        let mut device = std::ptr::null_mut();
        if get_handle(0, &mut device) != 0 {
            let _ = shutdown();
            return None;
        }

        let mut mem = NvmlMemory { total: 0, free: 0, used: 0 };
        if get_mem(device, &mut mem) != 0 {
            let _ = shutdown();
            return None;
        }

        let _ = shutdown();
        Some((mem.total, mem.free))
    }
}

#[cfg(target_os = "windows")]
fn query_wmi_vram() -> Option<u64> {
    use wmi::{COMLibrary, WMIConnection};
    
    let com = COMLibrary::new().ok()?;
    let wmi = WMIConnection::new(com).ok()?;
    
    #[derive(serde::Deserialize, Debug)]
    struct VideoController {
        #[serde(rename = "AdapterRAM")]
        adapter_ram: u64,
    }
    
    let results: Vec<VideoController> = wmi.raw_query("SELECT AdapterRAM FROM Win32_VideoController").ok()?;
    results.iter().map(|vc| vc.adapter_ram).max()
}

pub fn get_gpu_vram() -> VramInfo {
    #[cfg(target_os = "windows")]
    {
        if let Some((total, free)) = query_nvml_vram() {
            return VramInfo {
                total_bytes: total,
                free_bytes: free,
                source: "NVML".to_string(),
            };
        }
        if let Some(total) = query_wmi_vram() {
            return VramInfo {
                total_bytes: total,
                free_bytes: total / 2, // estimate 50% free
                source: "WMI".to_string(),
            };
        }
    }

    // Fallback if not Windows or queries fail
    VramInfo {
        total_bytes: 8 * 1024 * 1024 * 1024, // 8 GB
        free_bytes: 4 * 1024 * 1024 * 1024,
        source: "Fallback".to_string(),
    }
}

pub struct AsrJobGuard {
    _permit: tokio::sync::MutexGuard<'static, ()>,
    was_unloaded: bool,
}

impl AsrJobGuard {
    pub async fn finish(self, state: &AppState) -> Result<()> {
        if self.was_unloaded {
            log::info!("[scheduler] Reloading LLM model into VRAM...");
            let app_data = crate::storage::app_data_dir()?;
            let _ = crate::llm::LlmEngine::ensure_loaded(state, &app_data, 0.1).await;
        }
        Ok(())
    }
}

pub struct LlmJobGuard {
    _permit: tokio::sync::MutexGuard<'static, ()>,
}

pub struct GpuScheduler;

impl GpuScheduler {
    /// Acquires GPU access for an ASR job, unloading the LLM if VRAM is constrained.
    pub async fn start_asr(state: &AppState) -> Result<AsrJobGuard> {
        log::info!("[scheduler] Requesting GPU access for ASR job...");
        let permit = GPU_LOCK.lock().await;

        let vram = get_gpu_vram();
        log::info!(
            "[scheduler] Current GPU VRAM status: {} bytes total, {} bytes free (source: {})",
            vram.total_bytes,
            vram.free_bytes,
            vram.source
        );

        let mut was_unloaded = false;
        // If target GPU has less than 8 GB total VRAM, we unload the LLM
        if vram.total_bytes < 8 * 1024 * 1024 * 1024 {
            log::info!("[scheduler] GPU VRAM < 8GB ({} bytes). Unloading LLM GGUF model...", vram.total_bytes);
            let mut llm_model = state.llm_model.lock().await;
            if llm_model.is_some() {
                *llm_model = None;
                was_unloaded = true;
                log::info!("[scheduler] LLM GGUF model unloaded from VRAM.");
            } else {
                log::info!("[scheduler] LLM GGUF model was already unloaded.");
            }
        }

        Ok(AsrJobGuard {
            _permit: permit,
            was_unloaded,
        })
    }

    /// Acquires GPU access for an LLM job, ensuring it doesn't conflict with ASR.
    pub async fn start_llm() -> Result<LlmJobGuard> {
        log::info!("[scheduler] Requesting GPU access for LLM job...");
        let permit = GPU_LOCK.lock().await;
        Ok(LlmJobGuard {
            _permit: permit,
        })
    }
}
