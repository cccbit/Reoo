use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const GITHUB_REPO: &str = "cccbit/Reoo";
const GITHUB_API_LATEST: &str = "https://api.github.com/repos/cccbit/Reoo/releases/latest";
const GITHUB_WEB_LATEST: &str = "https://github.com/cccbit/Reoo/releases/latest";
const ALLOWED_DOWNLOAD_PREFIX: &str = "https://github.com/cccbit/Reoo/releases/download/";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub release_notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateDownloadProgress {
    pub downloaded: u64,
    pub total: u64,
    pub percent: u8,
    pub phase: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInstallResult {
    pub installer_path: String,
    pub should_exit: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[cfg(target_os = "windows")]
fn configure_hidden(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn configure_hidden(_cmd: &mut Command) {}

fn curl_binary() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "curl.exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "curl"
    }
}

fn http_get_text(url: &str, accept_github_json: bool) -> Result<String, String> {
    let ua = format!("Reoo/{}", env!("CARGO_PKG_VERSION"));
    let mut cmd = Command::new(curl_binary());
    cmd.args([
        "-fsSL",
        "--max-time",
        "15",
        "--connect-timeout",
        "8",
        "-H",
        &format!("User-Agent: {ua}"),
    ]);
    if accept_github_json {
        cmd.args(["-H", "Accept: application/vnd.github+json"]);
    }
    cmd.arg(url);
    cmd.stdin(Stdio::null());
    configure_hidden(&mut cmd);

    match cmd.output() {
        Ok(out) if out.status.success() => String::from_utf8(out.stdout)
            .map_err(|e| format!("响应编码无效: {e}")),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() {
                format!("HTTP 请求失败 (code {:?})", out.status.code())
            } else {
                err
            })
        }
        Err(spawn_err) => {
            #[cfg(target_os = "windows")]
            {
                let mut ps = Command::new("powershell.exe");
                ps.args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    &format!(
                        "$ProgressPreference='SilentlyContinue'; (Invoke-WebRequest -UseBasicParsing -TimeoutSec 15 -Headers @{{'User-Agent'='{ua}'}} -Uri '{url}').Content"
                    ),
                ]);
                ps.stdin(Stdio::null());
                configure_hidden(&mut ps);
                let out = ps
                    .output()
                    .map_err(|e| format!("无法执行网络请求 ({spawn_err}; {e})"))?;
                if out.status.success() {
                    return String::from_utf8(out.stdout)
                        .map_err(|e| format!("响应编码无效: {e}"));
                }
                Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
            }
            #[cfg(not(target_os = "windows"))]
            {
                Err(format!("无法启动 curl: {spawn_err}"))
            }
        }
    }
}

fn fetch_latest_tag_via_redirect() -> Result<String, String> {
    let ua = format!("Reoo/{}", env!("CARGO_PKG_VERSION"));
    let null_sink = if cfg!(target_os = "windows") {
        "NUL"
    } else {
        "/dev/null"
    };
    let mut cmd = Command::new(curl_binary());
    cmd.args([
        "-fsSL",
        "--max-time",
        "15",
        "--connect-timeout",
        "8",
        "-H",
        &format!("User-Agent: {ua}"),
        "-o",
        null_sink,
        "-w",
        "%{url_effective}",
        GITHUB_WEB_LATEST,
    ]);
    cmd.stdin(Stdio::null());
    configure_hidden(&mut cmd);

    let out = cmd.output().map_err(|e| format!("无法检查更新: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let final_url = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let marker = "/releases/tag/";
    let idx = final_url
        .find(marker)
        .ok_or_else(|| "未能解析最新版本标签".to_string())?;
    let tag = final_url[idx + marker.len()..]
        .split(['?', '#', '/'])
        .next()
        .unwrap_or("")
        .trim();
    if tag.is_empty() {
        return Err("最新版本标签为空".to_string());
    }
    Ok(tag.to_string())
}

fn parse_expanded_assets_html(html: &str, tag: &str) -> Vec<GithubAsset> {
    let prefix = format!("/{GITHUB_REPO}/releases/download/{tag}/");
    let mut assets = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (pos, _) in html.match_indices(&prefix) {
        let rest = &html[pos + prefix.len()..];
        let end = rest
            .find(['"', '\'', '<', '>', ' ', '\n', '\r', '?'])
            .unwrap_or(rest.len());
        let name = &rest[..end];
        if !name.is_empty() && !name.contains('/') && seen.insert(name.to_string()) {
            assets.push(GithubAsset {
                name: name.to_string(),
                browser_download_url: format!(
                    "https://github.com/{GITHUB_REPO}/releases/download/{tag}/{name}"
                ),
                size: 0,
            });
        }
    }
    assets
}

fn fetch_latest_release() -> Result<GithubRelease, String> {
    if let Ok(body) = http_get_text(GITHUB_API_LATEST, true)
        && let Ok(rel) = serde_json::from_str::<GithubRelease>(&body)
        && !rel.tag_name.is_empty()
    {
        return Ok(rel);
    }

    // 回退路径：绕过 GitHub REST API 未认证 60 次/小时速率限制
    let tag = fetch_latest_tag_via_redirect()?;
    let expanded_url = format!("https://github.com/{GITHUB_REPO}/releases/expanded_assets/{tag}");
    let assets = http_get_text(&expanded_url, false)
        .map(|html| parse_expanded_assets_html(&html, &tag))
        .unwrap_or_default();

    Ok(GithubRelease {
        html_url: format!("https://github.com/{GITHUB_REPO}/releases/tag/{tag}"),
        tag_name: tag,
        body: String::new(),
        assets,
    })
}

fn parse_semver(raw: &str) -> Option<(Vec<u64>, bool)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let (core, is_prerelease) = match trimmed.split_once('-') {
        Some((c, _)) => (c, true),
        None => (trimmed, false),
    };
    let core = core.split('+').next().unwrap_or(core);
    let mut nums = Vec::new();
    for part in core.split('.') {
        nums.push(part.parse::<u64>().ok()?);
    }
    if nums.is_empty() {
        return None;
    }
    Some((nums, is_prerelease))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let Some((cur_nums, cur_pre)) = parse_semver(current) else {
        return false;
    };
    let Some((lat_nums, lat_pre)) = parse_semver(latest) else {
        return false;
    };
    let max_len = cur_nums.len().max(lat_nums.len());
    for i in 0..max_len {
        let a = *cur_nums.get(i).unwrap_or(&0);
        let b = *lat_nums.get(i).unwrap_or(&0);
        if b > a {
            return true;
        }
        if b < a {
            return false;
        }
    }
    // 主版本号相同时，正式版高于预发布版
    cur_pre && !lat_pre
}

fn select_platform_asset_for<'a>(
    assets: &'a [GithubAsset],
    os: &str,
    arch: &str,
) -> Option<&'a GithubAsset> {
    let find_matching = |preds: &[fn(&str) -> bool]| -> Option<&'a GithubAsset> {
        for pred in preds {
            if let Some(found) = assets.iter().find(|a| pred(&a.name.to_ascii_lowercase())) {
                return Some(found);
            }
        }
        None
    };

    match (os, arch) {
        ("windows", "aarch64") => find_matching(&[
            |n| n.ends_with(".exe") && (n.contains("arm64") || n.contains("aarch64")),
            |n| n.ends_with(".msi") && (n.contains("arm64") || n.contains("aarch64")),
            |n| n.ends_with("-setup.exe") || n.ends_with(".exe"),
            |n| n.ends_with(".msi"),
        ]),
        ("windows", _) => find_matching(&[
            |n| n.ends_with(".exe") && (n.contains("x64") || n.contains("setup")),
            |n| n.ends_with(".exe"),
            |n| n.ends_with(".msi") && n.contains("x64"),
            |n| n.ends_with(".msi"),
        ]),
        ("macos", "aarch64") => find_matching(&[
            |n| n.ends_with(".dmg") && (n.contains("aarch64") || n.contains("arm64")),
            |n| n.ends_with(".dmg") && n.contains("universal"),
            |n| n.ends_with(".dmg"),
        ]),
        ("macos", _) => find_matching(&[
            |n| n.ends_with(".dmg") && (n.contains("x64") || n.contains("x86_64")),
            |n| n.ends_with(".dmg") && n.contains("universal"),
            |n| n.ends_with(".dmg"),
        ]),
        ("linux", "aarch64") => {
            if std::env::var_os("APPIMAGE").is_some() {
                find_matching(&[
                    |n| n.ends_with(".appimage") && (n.contains("arm64") || n.contains("aarch64")),
                    |n| n.ends_with(".deb") && (n.contains("arm64") || n.contains("aarch64")),
                    |n| n.ends_with(".rpm") && (n.contains("arm64") || n.contains("aarch64")),
                ])
            } else {
                find_matching(&[
                    |n| n.ends_with(".deb") && (n.contains("arm64") || n.contains("aarch64")),
                    |n| n.ends_with(".rpm") && (n.contains("arm64") || n.contains("aarch64")),
                    |n| n.ends_with(".appimage") && (n.contains("arm64") || n.contains("aarch64")),
                ])
            }
        }
        ("linux", _) => {
            if std::env::var_os("APPIMAGE").is_some() {
                find_matching(&[
                    |n| n.ends_with(".appimage"),
                    |n| n.ends_with(".deb"),
                    |n| n.ends_with(".rpm"),
                ])
            } else if Path::new("/usr/bin/dpkg").exists() {
                find_matching(&[
                    |n| n.ends_with(".deb"),
                    |n| n.ends_with(".appimage"),
                    |n| n.ends_with(".rpm"),
                ])
            } else if Path::new("/usr/bin/rpm").exists() {
                find_matching(&[
                    |n| n.ends_with(".rpm"),
                    |n| n.ends_with(".appimage"),
                    |n| n.ends_with(".deb"),
                ])
            } else {
                find_matching(&[
                    |n| n.ends_with(".appimage"),
                    |n| n.ends_with(".deb"),
                    |n| n.ends_with(".rpm"),
                ])
            }
        }
        _ => None,
    }
}

pub fn check_github_update() -> Result<UpdateCheckResult, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let release = fetch_latest_release()?;
    let latest_version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    let has_update = is_newer_version(&current_version, &latest_version);
    let release_url = if release.html_url.is_empty() {
        format!(
            "https://github.com/{GITHUB_REPO}/releases/tag/{}",
            release.tag_name
        )
    } else {
        release.html_url
    };

    let selected = select_platform_asset_for(
        &release.assets,
        std::env::consts::OS,
        std::env::consts::ARCH,
    );

    Ok(UpdateCheckResult {
        current_version,
        latest_version,
        has_update,
        release_url,
        release_notes: release.body,
        asset_name: selected.map(|a| a.name.clone()),
        asset_url: selected.map(|a| a.browser_download_url.clone()),
        asset_size: selected.and_then(|a| (a.size > 0).then_some(a.size)),
    })
}

fn sanitize_asset_filename(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err("更新文件名无效".to_string());
    }
    Ok(trimmed.to_string())
}

fn emit_progress(app: &AppHandle, downloaded: u64, total: u64, phase: &str) {
    let percent = if phase == "installing" {
        100
    } else if total > 0 {
        ((downloaded.saturating_mul(100)) / total).min(99) as u8
    } else {
        0
    };
    let _ = app.emit(
        "update-download-progress",
        UpdateDownloadProgress {
            downloaded,
            total,
            percent,
            phase: phase.to_string(),
        },
    );
}

fn download_file_with_progress(
    app: &AppHandle,
    url: &str,
    part_path: &Path,
    expected_size: u64,
) -> Result<(), String> {
    let _ = fs::remove_file(part_path);
    let ua = format!("Reoo/{}", env!("CARGO_PKG_VERSION"));
    let mut cmd = Command::new(curl_binary());
    cmd.args([
        "-fsSL",
        "--retry",
        "2",
        "--connect-timeout",
        "15",
        "-H",
        &format!("User-Agent: {ua}"),
        "-o",
    ]);
    cmd.arg(part_path);
    cmd.arg(url);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::piped());
    configure_hidden(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动下载进程: {e}"))?;

    emit_progress(app, 0, expected_size, "downloading");

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let mut err_buf = String::new();
                    if let Some(mut stderr) = child.stderr.take() {
                        use std::io::Read;
                        let _ = stderr.read_to_string(&mut err_buf);
                    }
                    let _ = fs::remove_file(part_path);
                    let msg = err_buf.trim();
                    return Err(if msg.is_empty() {
                        format!("下载失败 (退出码 {:?})", status.code())
                    } else {
                        format!("下载失败: {msg}")
                    });
                }
                break;
            }
            Ok(None) => {
                let downloaded = fs::metadata(part_path).map(|m| m.len()).unwrap_or(0);
                emit_progress(app, downloaded, expected_size, "downloading");
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = fs::remove_file(part_path);
                return Err(format!("监控下载进程失败: {e}"));
            }
        }
    }

    let final_size = fs::metadata(part_path)
        .map(|m| m.len())
        .unwrap_or(0);
    if final_size == 0 {
        let _ = fs::remove_file(part_path);
        return Err("下载的安装包为空".to_string());
    }
    emit_progress(app, final_size, expected_size.max(final_size), "downloading");
    Ok(())
}

fn launch_installer(path: &Path) -> Result<bool, String> {
    let lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    {
        if lower.ends_with(".msi") {
            Command::new("msiexec")
                .arg("/i")
                .arg(path)
                .spawn()
                .map_err(|e| format!("无法启动 MSI 安装程序: {e}"))?;
        } else {
            Command::new(path)
                .spawn()
                .map_err(|e| format!("无法启动安装程序: {e}"))?;
        }
        return Ok(true);
    }

    #[cfg(target_os = "macos")]
    {
        let _ = lower;
        Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("无法打开安装包: {e}"))?;
        return Ok(false);
    }

    #[cfg(target_os = "linux")]
    {
        if lower.ends_with(".appimage") {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(path) {
                let mut perms = meta.permissions();
                perms.set_mode(0o755);
                let _ = fs::set_permissions(path, perms);
            }
            Command::new(path)
                .spawn()
                .map_err(|e| format!("无法启动 AppImage: {e}"))?;
            return Ok(true);
        }
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("无法打开安装包: {e}"))?;
        return Ok(false);
    }

    #[allow(unreachable_code)]
    Err("当前平台暂不支持自动安装".to_string())
}

pub fn download_and_install_update(
    app: &AppHandle,
    asset_url: &str,
    asset_name: &str,
    expected_size: Option<u64>,
) -> Result<UpdateInstallResult, String> {
    if !asset_url.starts_with(ALLOWED_DOWNLOAD_PREFIX) {
        return Err("仅允许从 cccbit/Reoo 官方 GitHub Releases 下载更新".to_string());
    }
    let safe_name = sanitize_asset_filename(asset_name)?;
    let updates_dir: PathBuf = std::env::temp_dir().join("reoo-updates");
    fs::create_dir_all(&updates_dir).map_err(|e| format!("创建临时更新目录失败: {e}"))?;

    let dest_path = updates_dir.join(&safe_name);
    let part_path = updates_dir.join(format!("{safe_name}.part"));

    if let Err(err) = download_file_with_progress(
        app,
        asset_url,
        &part_path,
        expected_size.unwrap_or(0),
    ) {
        emit_progress(app, 0, 0, "error");
        return Err(err);
    }

    let _ = fs::remove_file(&dest_path);
    fs::rename(&part_path, &dest_path).map_err(|e| format!("保存安装包失败: {e}"))?;

    let final_size = fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
    emit_progress(app, final_size, final_size, "installing");

    let should_exit = launch_installer(&dest_path)?;

    Ok(UpdateInstallResult {
        installer_path: dest_path.to_string_lossy().to_string(),
        should_exit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_version("0.1.6", "0.1.7"));
        assert!(is_newer_version("0.1.6", "v0.2.0"));
        assert!(is_newer_version("0.1.9", "0.1.10"));
        assert!(is_newer_version("0.1.6-beta.1", "0.1.6"));
        assert!(!is_newer_version("0.1.6", "0.1.6"));
        assert!(!is_newer_version("0.1.6", "v0.1.5"));
        assert!(!is_newer_version("0.1.6", "0.1.6-rc.1"));
    }

    #[test]
    fn test_select_platform_asset_matches_release_matrix() {
        let assets = vec![
            GithubAsset {
                name: "Reoo-0.1.7-1.x86_64.rpm".into(),
                browser_download_url: "https://github.com/cccbit/Reoo/releases/download/v0.1.7/Reoo-0.1.7-1.x86_64.rpm".into(),
                size: 100,
            },
            GithubAsset {
                name: "Reoo_0.1.7_aarch64.dmg".into(),
                browser_download_url: "https://github.com/cccbit/Reoo/releases/download/v0.1.7/Reoo_0.1.7_aarch64.dmg".into(),
                size: 100,
            },
            GithubAsset {
                name: "Reoo_0.1.7_x64-setup.exe".into(),
                browser_download_url: "https://github.com/cccbit/Reoo/releases/download/v0.1.7/Reoo_0.1.7_x64-setup.exe".into(),
                size: 100,
            },
            GithubAsset {
                name: "Reoo_0.1.7_x64.dmg".into(),
                browser_download_url: "https://github.com/cccbit/Reoo/releases/download/v0.1.7/Reoo_0.1.7_x64.dmg".into(),
                size: 100,
            },
            GithubAsset {
                name: "Reoo_0.1.7_x64_en-US.msi".into(),
                browser_download_url: "https://github.com/cccbit/Reoo/releases/download/v0.1.7/Reoo_0.1.7_x64_en-US.msi".into(),
                size: 100,
            },
        ];

        assert_eq!(
            select_platform_asset_for(&assets, "windows", "x86_64").map(|a| a.name.as_str()),
            Some("Reoo_0.1.7_x64-setup.exe")
        );
        assert_eq!(
            select_platform_asset_for(&assets, "macos", "aarch64").map(|a| a.name.as_str()),
            Some("Reoo_0.1.7_aarch64.dmg")
        );
        assert_eq!(
            select_platform_asset_for(&assets, "macos", "x86_64").map(|a| a.name.as_str()),
            Some("Reoo_0.1.7_x64.dmg")
        );
    }

    #[test]
    fn test_parse_expanded_assets_html() {
        let html = r#"<a href="/cccbit/Reoo/releases/download/v0.1.7/Reoo_0.1.7_x64-setup.exe">exe</a>
                      <a href="/cccbit/Reoo/releases/download/v0.1.7/Reoo_0.1.7_aarch64.dmg">dmg</a>"#;
        let parsed = parse_expanded_assets_html(html, "v0.1.7");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "Reoo_0.1.7_x64-setup.exe");
        assert_eq!(
            parsed[1].browser_download_url,
            "https://github.com/cccbit/Reoo/releases/download/v0.1.7/Reoo_0.1.7_aarch64.dmg"
        );
    }
}
