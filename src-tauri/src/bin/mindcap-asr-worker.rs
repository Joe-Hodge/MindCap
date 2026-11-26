use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

// FFI Function Signatures
type FnAbiVersion = unsafe extern "C" fn() -> std::os::raw::c_int;
type FnLoad = unsafe extern "C" fn(gguf_path: *const std::os::raw::c_char) -> *mut std::os::raw::c_void;
type FnFree = unsafe extern "C" fn(ctx: *mut std::os::raw::c_void);
type FnTranscribePathJson = unsafe extern "C" fn(
    ctx: *mut std::os::raw::c_void,
    wav_path: *const std::os::raw::c_char,
    decoder: std::os::raw::c_int,
) -> *mut std::os::raw::c_char;
type FnFreeString = unsafe extern "C" fn(s: *mut std::os::raw::c_char);
type FnLastError = unsafe extern "C" fn(ctx: *mut std::os::raw::c_void) -> *const std::os::raw::c_char;

struct ParakeetDll {
    _lib: libloading::Library,
    abi_version: FnAbiVersion,
    load: FnLoad,
    free: FnFree,
    transcribe_path_json: FnTranscribePathJson,
    free_string: FnFreeString,
    last_error: FnLastError,
}

impl ParakeetDll {
    fn load(dll_path: &std::path::Path) -> Result<Self, String> {
        let lib = unsafe { libloading::Library::new(dll_path) }
            .map_err(|e| format!("Failed to load parakeet.dll: {}", e))?;

        unsafe {
            let abi_version = *lib
                .get::<FnAbiVersion>(b"parakeet_capi_abi_version\0")
                .map_err(|e| format!("Missing symbol parakeet_capi_abi_version: {}", e))?;
            let load = *lib
                .get::<FnLoad>(b"parakeet_capi_load\0")
                .map_err(|e| format!("Missing symbol parakeet_capi_load: {}", e))?;
            let free = *lib
                .get::<FnFree>(b"parakeet_capi_free\0")
                .map_err(|e| format!("Missing symbol parakeet_capi_free: {}", e))?;
            let transcribe_path_json = *lib
                .get::<FnTranscribePathJson>(b"parakeet_capi_transcribe_path_json\0")
                .map_err(|e| format!("Missing symbol parakeet_capi_transcribe_path_json: {}", e))?;
            let free_string = *lib
                .get::<FnFreeString>(b"parakeet_capi_free_string\0")
                .map_err(|e| format!("Missing symbol parakeet_capi_free_string: {}", e))?;
            let last_error = *lib
                .get::<FnLastError>(b"parakeet_capi_last_error\0")
                .map_err(|e| format!("Missing symbol parakeet_capi_last_error: {}", e))?;

            Ok(Self {
                _lib: lib,
                abi_version,
                load,
                free,
                transcribe_path_json,
                free_string,
                last_error,
            })
        }
    }
}

// JSON IPC structures
#[derive(Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
enum WorkerCommand {
    TranscribePathJson {
        wav_path: String,
        decoder: i32,
    },
    Exit,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum WorkerResponse {
    Ready {
        abi_version: i32,
    },
    Success {
        result_json: String,
    },
    Error {
        message: String,
    },
}

fn write_response(response: &WorkerResponse) {
    if let Ok(json_str) = serde_json::to_string(response) {
        println!("{}", json_str);
        let _ = io::stdout().flush();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        write_response(&WorkerResponse::Error {
            message: format!("Usage: {} <parakeet_dll_path> <gguf_model_path>", args[0]),
        });
        std::process::exit(1);
    }

    let dll_path = PathBuf::from(&args[1]);
    let model_path = PathBuf::from(&args[2]);

    // 1. Load DLL
    let dll = match ParakeetDll::load(&dll_path) {
        Ok(d) => d,
        Err(e) => {
            write_response(&WorkerResponse::Error { message: e });
            std::process::exit(1);
        }
    };

    // 2. ABI Version Check
    let abi_version = unsafe { (dll.abi_version)() };
    if abi_version < 2 {
        write_response(&WorkerResponse::Error {
            message: format!(
                "Incompatible parakeet.dll ABI version: expected >= 2, got {}",
                abi_version
            ),
        });
        std::process::exit(1);
    }

    // 3. Load GGUF model (CUDA initialization happens here)
    let c_model_path = match CString::new(model_path.to_string_lossy().into_owned()) {
        Ok(s) => s,
        Err(_) => {
            write_response(&WorkerResponse::Error {
                message: "Invalid model path characters".to_string(),
            });
            std::process::exit(1);
        }
    };

    let ctx = unsafe { (dll.load)(c_model_path.as_ptr()) };
    if ctx.is_null() {
        write_response(&WorkerResponse::Error {
            message: "Failed to initialize parakeet context/load GGUF model".to_string(),
        });
        std::process::exit(1);
    }

    // 4. Report Ready
    write_response(&WorkerResponse::Ready {
        abi_version: abi_version as i32,
    });

    // 5. Input Command Loop
    let stdin = io::stdin();
    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(_) => break,
        };

        let cmd: WorkerCommand = match serde_json::from_str(&line) {
            Ok(c) => c,
            Err(e) => {
                write_response(&WorkerResponse::Error {
                    message: format!("Failed to parse JSON command: {}", e),
                });
                continue;
            }
        };

        match cmd {
            WorkerCommand::TranscribePathJson { wav_path, decoder } => {
                let c_wav_path = match CString::new(wav_path) {
                    Ok(s) => s,
                    Err(_) => {
                        write_response(&WorkerResponse::Error {
                            message: "Invalid WAV path character".to_string(),
                        });
                        continue;
                    }
                };

                let raw_res_ptr = unsafe {
                    (dll.transcribe_path_json)(ctx, c_wav_path.as_ptr(), decoder as std::os::raw::c_int)
                };

                if raw_res_ptr.is_null() {
                    let err_ptr = unsafe { (dll.last_error)(ctx) };
                    let err_msg = if !err_ptr.is_null() {
                        unsafe { CStr::from_ptr(err_ptr).to_string_lossy().into_owned() }
                    } else {
                        "Unknown C++ exception or error".to_string()
                    };

                    write_response(&WorkerResponse::Error {
                        message: format!("Transcription failed: {}", err_msg),
                    });
                } else {
                    let res_str = unsafe { CStr::from_ptr(raw_res_ptr).to_string_lossy().into_owned() };
                    unsafe { (dll.free_string)(raw_res_ptr) };

                    write_response(&WorkerResponse::Success {
                        result_json: res_str,
                    });
                }
            }
            WorkerCommand::Exit => {
                break;
            }
        }
    }

    // Clean up
    unsafe {
        (dll.free)(ctx);
    }
}
