fn main() {
    voice_helper();
    tauri_build::build()
}

/// Compiles the small Swift dictation helper (`voice/main.swift`) for the target
/// arch. Without swiftc the app still builds; voice then reports it's missing.
fn voice_helper() {
    println!("cargo:rerun-if-changed=voice/main.swift");
    println!("cargo:rerun-if-changed=voice/Info.plist");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("corral-voice");
    let _ = std::fs::write(&out, b""); // placeholder so include_bytes! always works
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x86_64",
    };
    let status = std::process::Command::new("xcrun")
        .args(["swiftc", "-O", "-target", &format!("{arch}-apple-macos11"), "voice/main.swift", "-o"])
        .arg(&out)
        .args(["-Xlinker", "-sectcreate", "-Xlinker", "__TEXT", "-Xlinker", "__info_plist", "-Xlinker", "voice/Info.plist"])
        .status();
    if !matches!(status, Ok(s) if s.success()) {
        let _ = std::fs::write(&out, b"");
        println!("cargo:warning=swiftc failed or missing: voice dictation will be unavailable in this build");
    }
}
