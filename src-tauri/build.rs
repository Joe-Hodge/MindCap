use std::path::{Path, PathBuf};

fn copy_dll(path: &Path, dest_dir: &Path) {
    if path.extension().and_then(|s| s.to_str()) != Some("dll") {
        return;
    }

    if let Some(file_name) = path.file_name() {
        let dest_path = dest_dir.join(file_name);
        // Skip DLLs that are already up to date. Re-copying on every build is
        // wasted IO and fails noisily (os error 32) during dev-watcher rebuilds
        // while the running app holds the destination file locked.
        if let (Ok(src_meta), Ok(dest_meta)) = (path.metadata(), dest_path.metadata()) {
            let same_len = src_meta.len() == dest_meta.len();
            let dest_current = match (src_meta.modified(), dest_meta.modified()) {
                (Ok(src_time), Ok(dest_time)) => dest_time >= src_time,
                _ => false,
            };
            if same_len && dest_current {
                return;
            }
        }
        if let Err(err) = std::fs::copy(path, &dest_path) {
            println!(
                "cargo:warning=failed to copy runtime DLL {} to {}: {err}",
                path.display(),
                dest_path.display()
            );
        }
    }
}

fn copy_all_dlls(src_dir: &Path, dest_dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(src_dir) {
        for entry in entries.filter_map(Result::ok) {
            copy_dll(&entry.path(), dest_dir);
        }
    }
}

fn copy_named_dlls(src_dir: &Path, dest_dir: &Path, names: &[&str]) {
    for name in names {
        let path = src_dir.join(name);
        if path.exists() {
            copy_dll(&path, dest_dir);
        }
    }
}

fn cuda_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for key in [
        "CUDA_PATH",
        "CUDA_PATH_V13_2",
        "CUDA_PATH_V13_1",
        "CUDA_PATH_V13_0",
    ] {
        if let Ok(root) = std::env::var(key) {
            let root = PathBuf::from(root);
            dirs.push(root.join("bin").join("x64"));
            dirs.push(root.join("bin"));
        }
    }
    dirs
}

fn main() {
    // Copy local and native-inference DLLs to the output executable directory for
    // Windows loader startup. Without this, `cargo run` can fail before Rust code
    // executes with STATUS_DLL_NOT_FOUND.
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let dest_dir = std::path::Path::new(&out_dir).ancestors().nth(3).unwrap();
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));

    // This picks up parakeet.dll + ggml*.dll that are staged in src-tauri/
    copy_all_dlls(manifest_dir, dest_dir);

    // parakeet.cpp / GGML DLLs — override with PARAKEET_CPP_DIR for CI builds.
    // By default these are already in manifest_dir (copied above), but the env
    // var lets other machines point at a fresh CMake build of parakeet.cpp.
    if let Ok(pk_dir) = std::env::var("PARAKEET_CPP_DIR") {
        let pk_path = Path::new(&pk_dir);
        copy_named_dlls(
            pk_path,
            dest_dir,
            &["parakeet.dll"],
        );
        // GGML backend DLLs may be in a bin/ subdirectory
        copy_named_dlls(
            &pk_path.join("bin"),
            dest_dir,
            &["ggml.dll", "ggml-base.dll", "ggml-cpu.dll", "ggml-cuda.dll"],
        );
        // Or flat next to parakeet.dll
        copy_named_dlls(
            pk_path,
            dest_dir,
            &["ggml.dll", "ggml-base.dll", "ggml-cpu.dll", "ggml-cuda.dll"],
        );
    }

    // The shared sherpa-onnx crate stages its release DLLs. A custom build
    // can supply its matching runtime directory explicitly.
    if let Ok(sherpa_bin) = std::env::var("SHERPA_ONNX_BIN_DIR") {
        copy_all_dlls(Path::new(&sherpa_bin), dest_dir);
    }

    let cuda_runtime_dlls = ["cublas64_13.dll", "cublasLt64_13.dll", "cudart64_13.dll"];
    for dir in cuda_bin_dirs() {
        copy_named_dlls(&dir, dest_dir, &cuda_runtime_dlls);
    }

    tauri_build::build()
}
