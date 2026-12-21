use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/exalted-ui.rc");
    println!("cargo:rerun-if-changed=assets/exalted-icon.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let rc_template = manifest_dir.join("packaging/windows/exalted-ui.rc");
    let icon_dir = manifest_dir.join("assets");
    let icon_path = icon_dir.join("exalted-icon.ico");

    if !rc_template.exists() || !icon_path.exists() {
        return;
    }

    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.1".to_string());
    let mut parts = pkg_ver
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u16>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(1);
    let ver_csv = format!("{major},{minor},{patch},0");

    let Ok(template) = fs::read_to_string(&rc_template) else {
        return;
    };
    let rendered = template
        .replace("@VER_CSV@", &ver_csv)
        .replace("@VER_STR@", &pkg_ver);
    let generated_rc = out_dir.join("exalted-ui.rc");
    if fs::write(&generated_rc, rendered).is_err() {
        return;
    }

    let res_obj = out_dir.join("exalted-ui-res.o");
    for tool in ["windres", "x86_64-w64-mingw32-windres"] {
        let status = Command::new(tool)
            .arg("--include-dir")
            .arg(&icon_dir)
            .args(["-O", "coff", "-i"])
            .arg(&generated_rc)
            .arg("-o")
            .arg(&res_obj)
            .status();
        if matches!(status, Ok(s) if s.success()) && res_obj.exists() {
            println!("cargo:rustc-link-arg-bins={}", res_obj.display());
            return;
        }
    }

    println!(
        "cargo:warning=windres not found on PATH; Windows binary built without embedded icon resource"
    );
}
