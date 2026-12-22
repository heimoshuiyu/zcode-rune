use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_ghostty_vt)");
    println!("cargo:rustc-check-cfg=cfg(terminal_wasm_guest)");
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_LIB");
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_CACHE_DIR");
    probe_ghostty_vt();
    embed_windows_icon();

    println!("cargo:rerun-if-env-changed=ZCODE_RUNE_RUNTIME_PACK");
    if std::env::var_os("CARGO_FEATURE_EMBEDDED_RUNTIME").is_none() {
        return;
    }
    let manifest_dir = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo"),
    );
    let requested = std::env::var_os("ZCODE_RUNE_RUNTIME_PACK")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target").join("runtime-pack.zst"));
    let candidate = if requested.is_absolute() {
        requested
    } else {
        manifest_dir.join(requested)
    };
    if !candidate.is_file() {
        panic!(
            "embedded-runtime: runtime pack not found at {}.\n\
             Run: ZCODE_ROOT=/path/to/ZCode node scripts/bundle-runtime.mjs\n\
             (from the zcode-rune repository root, then rebuild).\n\
             Or build without --features embedded-runtime, or set ZCODE_RUNE_RUNTIME_PACK to an existing runtime-pack.zst.\n",
            candidate.display()
        );
    }
    let abs = std::fs::canonicalize(&candidate).unwrap_or(candidate);
    println!("cargo:rerun-if-changed={}", abs.display());
    println!(
        "cargo:rustc-env=ZCODE_RUNE_RUNTIME_PACK_ABS={}",
        abs.display()
    );
}

/// Locate a prebuilt `libghostty-vt.a` and enable `cfg(has_ghostty_vt)` on Linux x86_64 only.
/// When absent (macOS/Windows/other targets or a clean cache), the app compiles and falls back
/// to `AnsiLogView` instead of failing the build.
fn probe_ghostty_vt() {
    let override_lib = std::env::var_os("GHOSTTY_VT_LIB").filter(|v| !v.is_empty());
    if let Some(raw) = &override_lib {
        let path = PathBuf::from(raw);
        if !path.exists() {
            println!(
                "cargo:warning=GHOSTTY_VT_LIB `{}` does not exist; disabling Ghostty VT (AnsiLogView fallback)",
                path.display()
            );
            return;
        }
    }
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if target_os != "linux" || target_arch != "x86_64" {
        return;
    }
    let lib = if let Some(raw) = override_lib {
        let path = PathBuf::from(raw);
        match override_ghostty_vt_lib(&path) {
            Some(lib) => lib,
            None => {
                println!(
                    "cargo:warning=GHOSTTY_VT_LIB `{}` does not provide libghostty-vt.a; disabling Ghostty VT (AnsiLogView fallback)",
                    path.display()
                );
                return;
            }
        }
    } else {
        let Some(lib) = cache_ghostty_vt_lib() else {
            return;
        };
        lib
    };
    let Some(dir) = lib.parent() else {
        return;
    };
    println!("cargo:rustc-cfg=has_ghostty_vt");
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=ghostty-vt");
    println!("cargo:rerun-if-changed={}", lib.display());
}

fn override_ghostty_vt_lib(p: &Path) -> Option<PathBuf> {
    if p.is_file() {
        if p.file_name().and_then(|n| n.to_str()) == Some("libghostty-vt.a") {
            return Some(p.to_path_buf());
        }
        // GHOSTTY_VT_LIB may point at a differently named archive; stage it under the
        // link name opencode's build.rs expects.
        if let Ok(out) = std::env::var("OUT_DIR") {
            let staged = PathBuf::from(out).join("libghostty-vt.a");
            if std::fs::copy(p, &staged).is_ok() {
                println!("cargo:rerun-if-changed={}", p.display());
                return Some(staged);
            }
        }
        return None;
    }
    if p.is_dir() {
        let cand = p.join("libghostty-vt.a");
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Embed packaging/icons/zcode-rune.ico into Windows executables using LLVM's
/// llvm-rc + llvm-cvtres (no extra Cargo crates). Missing tools only warn and skip,
/// so non-LLVM Windows toolchains still build; set LLVM_RC / LLVM_CVTRES to override.
fn embed_windows_icon() {
    println!("cargo:rerun-if-env-changed=LLVM_RC");
    println!("cargo:rerun-if-env-changed=LLVM_CVTRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest_dir = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo"),
    );
    let icon = manifest_dir
        .join("packaging")
        .join("icons")
        .join("zcode-rune.ico");
    if !icon.is_file() {
        println!(
            "cargo:warning=Windows icon not found at {}; skipping icon resource",
            icon.display()
        );
        return;
    }
    println!("cargo:rerun-if-changed={}", icon.display());
    let Some(out_dir) = std::env::var_os("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let machine = match arch.as_str() {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "x86",
        _ => {
            println!("cargo:warning=unsupported Windows arch {arch}; skipping icon resource");
            return;
        }
    };
    let rc_exe = std::env::var_os("LLVM_RC").unwrap_or_else(|| OsString::from("llvm-rc"));
    let cvtres_exe =
        std::env::var_os("LLVM_CVTRES").unwrap_or_else(|| OsString::from("llvm-cvtres"));
    let icon_stage = out_dir.join("zcode-rune.ico");
    if let Err(err) = std::fs::copy(&icon, &icon_stage) {
        println!("cargo:warning=failed to stage Windows icon: {err}; skipping icon resource");
        return;
    }
    let rc_path = icon_stage.display().to_string().replace('\\', "/");
    let rc_file = out_dir.join("zcode-rune-icon.rc");
    let res_file = out_dir.join("zcode-rune-icon.res");
    let obj_file = out_dir.join("zcode-rune-icon.obj");
    if let Err(err) = std::fs::write(&rc_file, format!("1 ICON \"{rc_path}\"\n")) {
        println!(
            "cargo:warning=failed to write Windows resource script: {err}; skipping icon resource"
        );
        return;
    }
    let rc_ok = match Command::new(&rc_exe)
        .arg(format!("/FO{}", res_file.display()))
        .arg(&rc_file)
        .output()
    {
        Ok(output) if output.status.success() => true,
        Ok(output) => {
            println!(
                "cargo:warning=llvm-rc failed: {}; skipping Windows icon resource",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            false
        }
        Err(err) => {
            println!(
                "cargo:warning=could not run {}: {err}; skipping Windows icon resource (set LLVM_RC / LLVM_CVTRES)",
                rc_exe.to_string_lossy()
            );
            false
        }
    };
    if !rc_ok {
        return;
    }
    let cvtres_ok = match Command::new(&cvtres_exe)
        .arg(format!("/machine:{machine}"))
        .arg(format!("/out:{}", obj_file.display()))
        .arg(&res_file)
        .output()
    {
        Ok(output) if output.status.success() => true,
        Ok(output) => {
            println!(
                "cargo:warning=llvm-cvtres failed: {}; skipping Windows icon resource",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            false
        }
        Err(err) => {
            println!(
                "cargo:warning=could not run {}: {err}; skipping Windows icon resource",
                cvtres_exe.to_string_lossy()
            );
            false
        }
    };
    if !cvtres_ok {
        return;
    }
    println!("cargo:rustc-link-arg-bins={}", obj_file.display());
}

fn cache_ghostty_vt_lib() -> Option<PathBuf> {
    let cache_root = std::env::var_os("GHOSTTY_VT_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| {
                PathBuf::from(h)
                    .join(".cache")
                    .join("seer")
                    .join("ghostty-vt")
            })
        })?;
    // Exact known key first (same as opencode's build.rs for x86_64-unknown-linux-gnu).
    let exact = cache_root
        .join("ghostty-83fb95624b04-x86_64-linux-gnu.2.31-releasefast")
        .join("libghostty-vt.a");
    if exact.is_file() {
        return Some(exact);
    }
    // Then the glob `ghostty-*-x86_64-linux-gnu*/libghostty-vt.a`.
    let mut matches = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&cache_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with("ghostty-") && name.contains("x86_64") && name.contains("linux-gnu")
            {
                let lib = path.join("libghostty-vt.a");
                if lib.is_file() {
                    matches.push(lib);
                }
            }
        }
    }
    matches.sort();
    matches.into_iter().next()
}
