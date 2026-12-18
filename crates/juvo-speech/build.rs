//! On Windows the speech library is linked as DLLs, which its own build
//! script downloads into `target/sherpa-onnx-prebuilt`. Build caches (CI's
//! `rust-cache`, or deleting that folder by hand) can remove the files while
//! Cargo still believes that script is up to date, and then nothing links.
//! The same caches also remove the DLL copies that programs load at start,
//! which ends every test run with STATUS_DLL_NOT_FOUND. This script puts
//! both back when they are missing. It does nothing on other systems.

use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Must match the `sherpa-onnx` version in `Cargo.toml`.
const VERSION: &str = "2.0.4";
/// SHA-256 of the x64 archive of that version.
const X64_SHA256: &str = "895a0160132486804490370626028fc97eac9c2fa3fcf6284b838ebbe4d15050";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Only where this script can run the tools it needs.
    if !cfg!(target_os = "windows") || env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64")
    {
        return;
    }
    let Some(root) = prebuilt_root() else { return };
    let stem = format!("sherpa-onnx-v{VERSION}-win-x64-shared-MT-Release-lib");
    let lib = root.join(&stem).join("lib");
    // Looked at again on every build, so a pruned folder is noticed.
    println!(
        "cargo:rerun-if-changed={}",
        lib.join("sherpa-onnx-c-api.lib").display()
    );
    let complete =
        lib.join("sherpa-onnx-c-api.lib").is_file() && lib.join("sherpa-onnx-c-api.dll").is_file();
    if !complete {
        if let Err(problem) = restore(&root, &stem) {
            println!("cargo:warning=could not restore the speech library ({problem}); delete the `target` folder and build again");
            return;
        }
    }
    // Programs find the DLLs next to themselves or in the profile folder
    // (`target/debug`), which Cargo puts on the path for `cargo run` and
    // `cargo test`. The library's script copies them there once; caches
    // remove the copies, so they are put back here.
    if let Some(profile) = profile_dir() {
        println!(
            "cargo:rerun-if-changed={}",
            profile.join("sherpa-onnx-c-api.dll").display()
        );
        if let Err(problem) = copy_dlls(&lib, &profile) {
            println!("cargo:warning=could not copy the speech library's DLLs ({problem})");
        }
    }
}

/// `target/<profile>`: the parent of the `build` folder this script runs in.
fn profile_dir() -> Option<PathBuf> {
    let out = PathBuf::from(env::var_os("OUT_DIR")?);
    let build = out
        .ancestors()
        .find(|p| p.file_name() == Some(OsStr::new("build")))?;
    build.parent().map(Path::to_path_buf)
}

fn copy_dlls(from: &Path, to: &Path) -> Result<(), String> {
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension() != Some(OsStr::new("dll")) {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let dest = to.join(name);
        let same = match (std::fs::metadata(&path), std::fs::metadata(&dest)) {
            (Ok(a), Ok(b)) => a.len() == b.len(),
            _ => false,
        };
        if !same {
            std::fs::copy(&path, &dest).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// The same folder the library's build script uses.
fn prebuilt_root() -> Option<PathBuf> {
    let target = match env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let out = PathBuf::from(env::var_os("OUT_DIR")?);
            out.ancestors()
                .find(|p| p.file_name() == Some(OsStr::new("target")))?
                .to_path_buf()
        }
    };
    Some(target.join("sherpa-onnx-prebuilt"))
}

/// Windows' own copy of a tool. Git for Windows puts a different `tar` first
/// on the path of many machines, and that one reads `C:\…` as a remote host.
fn system_tool(name: &str) -> PathBuf {
    let root = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root)
        .join("System32")
        .join(format!("{name}.exe"))
}

fn run(program: &str, args: &[&OsStr]) -> Result<Vec<u8>, String> {
    let out = Command::new(system_tool(program))
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("{program} failed"))
    }
}

fn restore(root: &Path, stem: &str) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let archive = root.join(format!("{stem}.tar.bz2"));
    if !archive.is_file() {
        let url = format!(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/v{VERSION}/{stem}.tar.bz2"
        );
        run(
            "curl",
            &[
                "-sSfL".as_ref(),
                "-o".as_ref(),
                archive.as_os_str(),
                url.as_ref(),
            ],
        )?;
    }
    // certutil prints the hash on its second line, with spaces on old Windows.
    let listing = run(
        "certutil",
        &["-hashfile".as_ref(), archive.as_os_str(), "SHA256".as_ref()],
    )?;
    let hash: String = String::from_utf8_lossy(&listing)
        .lines()
        .nth(1)
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_ascii_lowercase();
    if hash != X64_SHA256 {
        let _ = std::fs::remove_file(&archive);
        return Err("the downloaded archive does not match its checksum".into());
    }
    run(
        "tar",
        &[
            "-xjf".as_ref(),
            archive.as_os_str(),
            "-C".as_ref(),
            root.as_os_str(),
        ],
    )?;
    Ok(())
}
