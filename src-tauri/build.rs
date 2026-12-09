fn main() {
    #[cfg(target_os = "windows")]
    if let Ok(out_dir) = std::env::var("OUT_DIR") {
        if out_dir.contains(' ') {
            use std::os::windows::process::CommandExt;
            if let Ok(output) = std::process::Command::new("cmd")
                .raw_arg(format!("/C for %I in (\"{}\") do @echo %~sI", out_dir))
                .output()
            {
                let short = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !short.is_empty() && !short.contains(' ') {
                    std::env::set_var("OUT_DIR", short);
                }
            }
        }

        // On windows-gnu, webview2-com-sys links dynamically to WebView2Loader.dll.
        // Copy it next to the built binary so local GNU builds run directly.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            let out_path = std::path::PathBuf::from(&out_dir);
            if let Some(build_dir) = out_path.parent().and_then(|p| p.parent()) {
                if let Some(profile_dir) = build_dir.parent() {
                    if let Ok(entries) = std::fs::read_dir(build_dir) {
                        for entry in entries.flatten() {
                            let name = entry.file_name();
                            if name.to_string_lossy().starts_with("webview2-com-sys-") {
                                let dll = entry.path().join("out").join("x64").join("WebView2Loader.dll");
                                if dll.exists() {
                                    let dest = profile_dir.join("WebView2Loader.dll");
                                    if !dest.exists() {
                                        let _ = std::fs::copy(&dll, dest);
                                    }
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    tauri_build::build()
}
