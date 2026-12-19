use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn rc_candidates_in_bin_root(root: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    versions.reverse();
    for ver in versions {
        let candidate = ver.join("x64").join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_rc() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("RC_EXE") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }

    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(sdk_dir) = env::var("WindowsSdkDir") {
        let sdk = PathBuf::from(sdk_dir);
        if sdk.join("bin").is_dir() {
            roots.push(sdk.join("bin"));
        } else {
            roots.push(sdk);
        }
    }
    if let Ok(pf86) = env::var("ProgramFiles(x86)") {
        roots.push(PathBuf::from(pf86).join(r"Windows Kits\10\bin"));
    }
    if let Ok(pf) = env::var("ProgramFiles") {
        roots.push(PathBuf::from(pf).join(r"Windows Kits\10\bin"));
    }

    for root in roots {
        if let Some(candidate) = rc_candidates_in_bin_root(&root) {
            return Some(candidate);
        }
    }

    None
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_file = manifest_dir.join("app.rc");
    let res_file = out_dir.join("app.res");

    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/app-icon.ico");
    println!("cargo:rerun-if-env-changed=RC_EXE");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");

    let rc_exe = find_rc().unwrap_or_else(|| {
        panic!(
            "未找到 Windows SDK 的 rc.exe；请安装 Windows SDK、设置 WindowsSdkDir，或通过环境变量 RC_EXE 指定 rc.exe 完整路径"
        )
    });

    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .current_dir(&manifest_dir)
        .status()
        .unwrap_or_else(|e| panic!("启动 rc.exe 失败 ({}): {}", rc_exe.display(), e));

    if !status.success() {
        panic!("rc.exe 编译资源失败，退出码: {:?}", status.code());
    }

    let res_path = Path::new(&res_file);
    println!("cargo:rustc-link-arg={}", res_path.display());
}