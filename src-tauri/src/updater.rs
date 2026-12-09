use futures_util::StreamExt;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

use crate::protocol::APP_VERSION;

pub const DEFAULT_GITHUB_REPO: &str = "IcaroGundim/localcontrol";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_name: String,
    pub notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    pub html_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: u8,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    assets: Vec<GithubAsset>,
}

pub fn normalize_version(tag: &str) -> Result<Version, String> {
    let cleaned = tag.trim().trim_start_matches(['v', 'V']);
    Version::parse(cleaned).map_err(|e| format!("Versão inválida '{tag}': {e}"))
}

pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    match (normalize_version(current), normalize_version(latest_tag)) {
        (Ok(cur), Ok(lat)) => lat > cur,
        _ => false,
    }
}

fn select_windows_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("localcontrol.exe"))
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        })
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("LocalControl/{APP_VERSION}"))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("Falha ao iniciar cliente HTTP: {e}"))
}

pub async fn check_for_updates(repo: Option<String>) -> Result<UpdateInfo, String> {
    let repo_slug = repo
        .filter(|r| !r.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_GITHUB_REPO.to_string());

    let url = format!("https://api.github.com/repos/{repo_slug}/releases/latest");
    let client = build_http_client()?;

    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Erro ao consultar GitHub: {e}"))?;

    if resp.status().as_u16() == 404 {
        return Ok(UpdateInfo {
            current_version: APP_VERSION.to_string(),
            latest_version: APP_VERSION.to_string(),
            has_update: false,
            release_name: "Nenhuma release publicada ainda".to_string(),
            notes: "Publique uma release no GitHub (ex: tag v0.2.0) para habilitar atualizações em 1 clique.".to_string(),
            asset_name: None,
            asset_url: None,
            asset_size: None,
            html_url: format!("https://github.com/{repo_slug}/releases"),
        });
    }

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub respondeu com status HTTP {}",
            resp.status()
        ));
    }

    let release: GithubRelease = resp
        .json()
        .await
        .map_err(|e| format!("Falha ao ler resposta do GitHub: {e}"))?;

    let latest_clean = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let has_update = is_newer_version(APP_VERSION, &release.tag_name);
    let asset = select_windows_asset(&release.assets);

    Ok(UpdateInfo {
        current_version: APP_VERSION.to_string(),
        latest_version: latest_clean,
        has_update,
        release_name: release
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| release.tag_name.clone()),
        notes: release.body.unwrap_or_default(),
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size),
        html_url: release.html_url,
    })
}

pub async fn download_and_install_update(
    app: AppHandle,
    asset_url: String,
) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Err(
            "A autoatualização substitui o executável compilado (.exe). Execute a partir do executável de produção."
                .to_string(),
        );
    }

    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Não foi possível localizar o executável atual: {e}"))?;
    let parent_dir = current_exe
        .parent()
        .ok_or_else(|| "Diretório do executável inválido.".to_string())?;

    let staged_path: PathBuf = parent_dir.join("localcontrol.exe.new");
    let backup_path: PathBuf = parent_dir.join("localcontrol.exe.old");

    let client = build_http_client()?;
    let resp = client
        .get(&asset_url)
        .send()
        .await
        .map_err(|e| format!("Erro ao baixar atualização: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Falha ao baixar atualização (HTTP {})",
            resp.status()
        ));
    }

    let total = resp.content_length();
    let mut file = tokio::fs::File::create(&staged_path)
        .await
        .map_err(|e| format!("Sem permissão para gravar em {}: {e}", staged_path.display()))?;

    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut first_chunk_checked = false;

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("Erro durante download: {e}"))?;
        if !first_chunk_checked {
            first_chunk_checked = true;
            if cfg!(target_os = "windows") && (chunk.len() < 2 || &chunk[0..2] != b"MZ") {
                let _ = tokio::fs::remove_file(&staged_path).await;
                return Err("O arquivo baixado não é um executável Windows válido.".to_string());
            }
        }
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("Erro ao salvar atualização: {e}"))?;
        downloaded += chunk.len() as u64;

        let percent = total
            .map(|t| ((downloaded.saturating_mul(100)) / t.max(1)).min(100) as u8)
            .unwrap_or(0);
        let _ = app.emit(
            "update-progress",
            UpdateProgress {
                downloaded,
                total,
                percent,
            },
        );
    }

    file.flush()
        .await
        .map_err(|e| format!("Erro ao finalizar arquivo: {e}"))?;
    drop(file);

    // Clean any leftover backup from previous update
    let _ = std::fs::remove_file(&backup_path);

    // Atomic Windows self-replace: Windows permits renaming a running .exe
    std::fs::rename(&current_exe, &backup_path)
        .map_err(|e| format!("Falha ao preparar substituição do executável: {e}"))?;

    if let Err(err) = std::fs::rename(&staged_path, &current_exe) {
        let _ = std::fs::rename(&backup_path, &current_exe);
        return Err(format!("Falha ao ativar nova versão: {err}"));
    }

    std::process::Command::new(&current_exe)
        .spawn()
        .map_err(|e| format!("Atualização aplicada, mas falhou ao reiniciar: {e}"))?;

    app.exit(0);
    Ok(())
}

/// Removes leftover `.old` backup executables created by a previous self-update.
pub fn cleanup_old_updater_files() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let old = dir.join("localcontrol.exe.old");
            if old.exists() {
                let _ = std::fs::remove_file(old);
            }
            let staged = dir.join("localcontrol.exe.new");
            if staged.exists() {
                let _ = std::fs::remove_file(staged);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }
}
