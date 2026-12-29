use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("RC") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for drive in ['C', 'D', 'E', 'F', 'G', 'H'] {
        let root = PathBuf::from(format!("{drive}:\\Program Files (x86)\\Windows Kits\\10\\bin"));
        if root.is_dir() { roots.push(root); }
        let root2 = PathBuf::from(format!("{drive}:\\Windows Kits\\10\\bin"));
        if root2.is_dir() { roots.push(root2); }
    }
    if let Some(kits) = env::var_os("WindowsSdkDir") {
        roots.push(PathBuf::from(kits).join("bin"));
    }
    for root in roots {
        let mut versions: Vec<PathBuf> = fs::read_dir(root)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for version in versions {
            let rc = version.join("x64").join("rc.exe");
            if rc.is_file() { return Some(rc); }
        }
    }
    None
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let manifest = manifest_dir.join("app.manifest");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=Assets/AppIcon.ico");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());

    // Compile icon + version resource with the Windows SDK resource compiler.
    // The generated .res stays in OUT_DIR; generated binaries are never committed.
    let res = out_dir.join("app.res");
    if let Some(rc) = find_rc() {
        let status = Command::new(rc)
            .current_dir(&manifest_dir)
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg("app.rc")
            .status();
        if matches!(status, Ok(s) if s.success()) && res.is_file() {
            println!("cargo:rustc-link-arg-bins={}", res.display());
        } else {
            println!("cargo:warning=rc.exe failed; building without icon/version resource");
        }
    } else {
        println!("cargo:warning=rc.exe not found in Windows SDK; building without icon/version resource");
    }
}
