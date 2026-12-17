use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotExitTab {
    pub id: String,
    pub title: String,
    pub path: Option<String>,
    pub content: String,
    pub dirty: bool,
    pub language: String,
    pub cursor_line: usize,
    pub cursor_col: usize,
}

fn default_locale() -> String {
    "zh".to_string()
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_accent() -> String {
    "slate".to_string()
}

fn default_startup_mode() -> String {
    "new_session".to_string()
}

fn default_word_wrap() -> bool {
    true
}

fn default_font_size() -> u32 {
    14
}

fn default_font_family() -> String {
    "default".to_string()
}

fn default_sidebar_open() -> bool {
    true
}

fn default_auto_update() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SessionSnapshot {
    pub workspace_root: Option<String>,
    pub active_tab_id: Option<String>,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_startup_mode")]
    pub startup_mode: String,
    #[serde(default = "default_word_wrap")]
    pub word_wrap: bool,
    #[serde(default = "default_font_size")]
    pub font_size: u32,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_sidebar_open")]
    pub sidebar_open: bool,
    #[serde(default = "default_auto_update")]
    pub auto_update: bool,
    pub tabs: Vec<HotExitTab>,
}

/// 按需懒加载单层目录内容（目录排在前面，按名称排序）
pub fn list_directory(dir: &Path) -> Result<Vec<FileNode>, String> {
    let read_dir = fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut nodes = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == ".git" || name == "node_modules" || name == "target" {
            continue;
        }
        let path = entry.path();
        let is_dir = path.is_dir();
        nodes.push(FileNode {
            name,
            path: path.to_string_lossy().to_string(),
            is_dir,
        });
    }
    nodes.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(nodes)
}

fn session_file_path() -> Option<PathBuf> {
    let dirs = ProjectDirs::from("com", "reoo", "Reoo")?;
    let data_dir = dirs.data_local_dir();
    let _ = fs::create_dir_all(data_dir);
    Some(data_dir.join("hot_exit_session.json"))
}

pub fn save_session(snapshot: &SessionSnapshot) -> Result<(), String> {
    let Some(path) = session_file_path() else {
        return Err("无法定位应用数据目录".to_string());
    };
    let json = serde_json::to_string_pretty(snapshot).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

pub fn load_session() -> Option<SessionSnapshot> {
    let path = session_file_path()?;
    let data = fs::read_to_string(path).ok()?;
    serde_json::from_str(&data).ok()
}

/// 同目录安全重命名（拒绝空名、路径分隔符与同名覆盖）
pub fn rename_entry(old_path: &Path, new_name: &str) -> Result<String, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("无效的文件名".to_string());
    }
    let parent = old_path.parent().ok_or_else(|| "无法获取父目录".to_string())?;
    let dest = parent.join(trimmed);
    if dest == old_path {
        return Ok(dest.to_string_lossy().to_string());
    }
    if dest.exists() {
        return Err(if dest.is_dir() {
            format!("该目录下已存在同名文件夹「{trimmed}」")
        } else {
            format!("该目录下已存在同名文件「{trimmed}」")
        });
    }
    fs::rename(old_path, &dest).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().to_string())
}

/// 删除文件或目录
pub fn delete_entry(target: &Path) -> Result<(), String> {
    if !target.exists() {
        return Ok(());
    }
    if target.is_dir() {
        fs::remove_dir_all(target).map_err(|e| e.to_string())
    } else {
        fs::remove_file(target).map_err(|e| e.to_string())
    }
}

/// 在指定目录下新建空文件或文件夹
pub fn create_entry(parent_dir: &Path, name: &str, is_dir: bool) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("无效的名称".to_string());
    }
    let dest = parent_dir.join(trimmed);
    if dest.exists() {
        return Err(if dest.is_dir() {
            format!("该目录下已存在同名文件夹「{trimmed}」")
        } else {
            format!("该目录下已存在同名文件「{trimmed}」，系统不允许同目录重名")
        });
    }
    if is_dir {
        fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    } else {
        fs::write(&dest, b"").map_err(|e| e.to_string())?;
    }
    Ok(dest.to_string_lossy().to_string())
}

/// 粘贴文件或文件夹到目标目录（支持复制自动重命名防冲突、剪切移动含跨盘回退）
pub fn paste_entry(src: &Path, dest_dir: &Path, is_cut: bool) -> Result<String, String> {
    if !src.exists() {
        return Err("源文件不存在".to_string());
    }
    if !dest_dir.is_dir() {
        return Err("目标不是有效文件夹".to_string());
    }
    // 防止将父文件夹复制或移动到自身或其子目录中
    if src.is_dir() && dest_dir.starts_with(src) {
        return Err("不能将文件夹粘贴到自身子目录中".to_string());
    }

    let file_name = src
        .file_name()
        .ok_or_else(|| "无法解析源文件名".to_string())?;
    let mut dest = dest_dir.join(file_name);

    // 剪切到同一个目录且未改名时直接返回
    if is_cut && dest == src {
        return Ok(dest.to_string_lossy().to_string());
    }

    // 同名冲突时自动生成不冲突副本名称
    if dest.exists() {
        dest = next_available_path(dest_dir, src);
    }

    if is_cut {
        if fs::rename(src, &dest).is_err() {
            // 跨盘符移动回退：先复制再删除源
            copy_recursive(src, &dest)?;
            delete_entry(src)?;
        }
    } else {
        copy_recursive(src, &dest)?;
    }

    Ok(dest.to_string_lossy().to_string())
}

fn next_available_path(dest_dir: &Path, src: &Path) -> PathBuf {
    let is_dir = src.is_dir();
    let stem = if is_dir {
        src.file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "folder".to_string())
    } else {
        src.file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".to_string())
    };
    let ext = if is_dir {
        None
    } else {
        src.extension().map(|e| e.to_string_lossy().to_string())
    };

    for idx in 1..10_000 {
        let suffix = if idx == 1 {
            " copy".to_string()
        } else {
            format!(" copy {idx}")
        };
        let candidate_name = match &ext {
            Some(e) => format!("{stem}{suffix}.{e}"),
            None => format!("{stem}{suffix}"),
        };
        let candidate = dest_dir.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dest_dir.join(format!("{stem}_copy"))
}

fn copy_recursive(src: &Path, dest: &Path) -> Result<(), String> {
    if src.is_dir() {
        fs::create_dir_all(dest).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
            let child_src = entry.path();
            let child_dest = dest.join(entry.file_name());
            copy_recursive(&child_src, &child_dest)?;
        }
    } else {
        fs::copy(src, dest).map_err(|e| e.to_string())?;
    }
    Ok(())
}
