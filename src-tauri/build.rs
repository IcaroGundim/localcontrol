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
    }
    tauri_build::build()
}
