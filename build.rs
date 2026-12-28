//! Embeds the native Windows application icon and version metadata into `txrx.exe`
//! without adding external build-time crate dependencies.

fn main() {
    println!("cargo:rerun-if-changed=assets/windows/txrx.rc");
    println!("cargo:rerun-if-changed=assets/icons/txrx.ico");

    #[cfg(target_os = "windows")]
    embed_windows_resources();
}

#[cfg(target_os = "windows")]
fn embed_windows_resources() {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    let out_dir = match std::env::var_os("OUT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };
    let res_path = out_dir.join("txrx.res");
    let rc_file = Path::new("assets/windows/txrx.rc");
    if !rc_file.exists() {
        return;
    }

    let rc_exe = find_windows_rc_exe();
    let Some(rc_bin) = rc_exe else {
        println!("cargo:warning=Windows rc.exe not found; building txrx.exe without embedded icon");
        return;
    };

    let status = Command::new(&rc_bin)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(rc_file)
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bin=txrx={}", res_path.display());
        }
        Ok(s) => {
            println!("cargo:warning=rc.exe exited with {s}; skipping embedded Windows icon");
        }
        Err(err) => {
            println!("cargo:warning=failed to run rc.exe ({err}); skipping embedded Windows icon");
        }
    }
}

#[cfg(target_os = "windows")]
fn find_windows_rc_exe() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    use std::process::Command;

    if Command::new("rc.exe")
        .arg("/?")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
    {
        return Some(PathBuf::from("rc.exe"));
    }

    let kits_root = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(&kits_root)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    candidates.sort();
    candidates.pop()
}
