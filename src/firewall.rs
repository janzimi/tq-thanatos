use crate::config::BotConfig;
use crate::i18n::Lang;
use crate::win_api;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

include!(concat!(env!("OUT_DIR"), "/firewall_assets.rs"));

pub const FIREWALL_FOLDER: &str = "_Firewall";

#[derive(Debug, Clone)]
pub enum FirewallSource {
    Embedded {
        file_count: usize,
        total_bytes: u64,
    },
    External {
        dir: PathBuf,
        file_count: usize,
        total_bytes: u64,
    },
    Missing,
}

impl FirewallSource {
    pub fn is_available(&self) -> bool {
        !matches!(self, FirewallSource::Missing)
    }

    pub fn summary(&self, lang: Lang) -> String {
        match self {
            FirewallSource::Embedded {
                file_count,
                total_bytes,
            } => {
                let size = format_bytes(*total_bytes, lang);
                match lang {
                    Lang::Ru => format!(
                        "Встроен в .exe ({} файлов, {}) — готово к распространению одним файлом",
                        file_count, size
                    ),
                    Lang::En => format!(
                        "Embedded in .exe ({} files, {}) — ready as a single portable file",
                        file_count, size
                    ),
                }
            }
            FirewallSource::External {
                dir,
                file_count,
                total_bytes,
            } => {
                let size = format_bytes(*total_bytes, lang);
                match lang {
                    Lang::Ru => format!(
                        "Внешняя папка {} ({} файлов, {})",
                        dir.display(),
                        file_count,
                        size
                    ),
                    Lang::En => format!(
                        "External folder {} ({} files, {})",
                        dir.display(),
                        file_count,
                        size
                    ),
                }
            }
            FirewallSource::Missing => lang
                .tr(
                    "Не найден: положи _Firewall в корень проекта перед сборкой или рядом с .exe",
                    "Not found: place _Firewall in the project root before building or next to the .exe",
                )
                .to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SaveStatus {
    pub save_dir: PathBuf,
    pub save_dir_exists: bool,
    pub firewall_installed: bool,
    pub installed_file_count: usize,
    pub other_characters: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct InstallReport {
    pub files_written: usize,
    pub bytes_written: u64,
    pub target_dir: PathBuf,
    pub backup_dir: Option<PathBuf>,
}

pub fn default_save_main_dir() -> PathBuf {
    win_api::documents_dir()
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Default\Documents"))
        .join("My Games")
        .join("Titan Quest - Immortal Throne")
        .join("SaveData")
        .join("Main")
}

pub fn alt_save_main_dir() -> Option<PathBuf> {
    let docs = win_api::documents_dir()?;
    let candidate = docs
        .join("My Games")
        .join("Titan Quest")
        .join("SaveData")
        .join("Main");
    if candidate.is_dir() {
        Some(candidate)
    } else {
        None
    }
}

pub fn resolved_save_main_dir(cfg: &BotConfig) -> PathBuf {
    let trimmed = cfg.save_main_dir.trim();
    if trimmed.is_empty() {
        default_save_main_dir()
    } else {
        PathBuf::from(trimmed)
    }
}

pub fn detect_source() -> FirewallSource {
    if !EMBEDDED_FIREWALL_FILES.is_empty() {
        let total_bytes: u64 = EMBEDDED_FIREWALL_FILES
            .iter()
            .map(|&(_, bytes)| bytes.len() as u64)
            .sum();
        return FirewallSource::Embedded {
            file_count: EMBEDDED_FIREWALL_FILES.len(),
            total_bytes,
        };
    }

    let candidates = [
        BotConfig::exe_dir().join(FIREWALL_FOLDER),
        PathBuf::from(FIREWALL_FOLDER),
    ];

    for dir in candidates {
        if dir.join("Player.chr").is_file() {
            let mut list = Vec::new();
            collect_external_files(&dir, &dir, 0, &mut list);
            let total_bytes: u64 = list
                .iter()
                .filter_map(|(_, p)| fs::metadata(p).ok().map(|m| m.len()))
                .sum();
            return FirewallSource::External {
                dir,
                file_count: list.len(),
                total_bytes,
            };
        }
    }

    FirewallSource::Missing
}

pub fn inspect_save_dir(save_dir: &Path) -> SaveStatus {
    let save_dir_exists = save_dir.is_dir();
    let fw_dir = save_dir.join(FIREWALL_FOLDER);
    let firewall_installed = fw_dir.join("Player.chr").is_file();
    let installed_file_count = if fw_dir.is_dir() {
        count_files(&fw_dir)
    } else {
        0
    };

    let mut other_characters = Vec::new();
    if save_dir_exists {
        if let Ok(entries) = fs::read_dir(save_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if name.eq_ignore_ascii_case(FIREWALL_FOLDER) {
                    continue;
                }
                if path.join("Player.chr").is_file() {
                    other_characters.push(name);
                }
            }
        }
    }
    other_characters.sort_by_key(|s| s.to_ascii_lowercase());

    SaveStatus {
        save_dir: save_dir.to_path_buf(),
        save_dir_exists,
        firewall_installed,
        installed_file_count,
        other_characters,
    }
}

fn err_create_dir(path: &Path, err: &std::io::Error, lang: Lang) -> String {
    match lang {
        Lang::Ru => format!("Не удалось создать папку {}: {}", path.display(), err),
        Lang::En => format!("Failed to create folder {}: {}", path.display(), err),
    }
}

pub fn install_firewall(
    source: &FirewallSource,
    save_dir: &Path,
    make_backup: bool,
    lang: Lang,
) -> Result<InstallReport, String> {
    if !source.is_available() {
        let msg = lang.tr(
            "Источник _Firewall не найден. Положи папку _Firewall рядом с .exe или пересобери проект с ней.",
            "_Firewall source not found. Place _Firewall next to the .exe or rebuild with it included.",
        );
        return Err(msg.to_string());
    }

    fs::create_dir_all(save_dir).map_err(|e| err_create_dir(save_dir, &e, lang))?;

    let target_dir = save_dir.join(FIREWALL_FOLDER);
    let mut backup_dir: Option<PathBuf> = None;

    if target_dir.exists() && make_backup {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backups_root = save_dir.parent().unwrap_or(save_dir).join("_Backups");
        fs::create_dir_all(&backups_root).map_err(|e| match lang {
            Lang::Ru => format!(
                "Не удалось создать папку резервных копий {}: {}",
                backups_root.display(),
                e
            ),
            Lang::En => format!(
                "Failed to create backups folder {}: {}",
                backups_root.display(),
                e
            ),
        })?;
        let candidate = backups_root.join(format!("{}_{}", FIREWALL_FOLDER, ts));
        fs::rename(&target_dir, &candidate).map_err(|e| match lang {
            Lang::Ru => format!(
                "Не удалось перенести старую папку _Firewall в резервную копию (закрой Titan Quest!): {}",
                e
            ),
            Lang::En => format!(
                "Failed to move old _Firewall to backup (close Titan Quest first!): {}",
                e
            ),
        })?;
        backup_dir = Some(candidate);
    }

    let write_res = match source {
        FirewallSource::Embedded { .. } => write_embedded_files(&target_dir, lang),
        FirewallSource::External { dir, .. } => write_external_files(dir, &target_dir, lang),
        FirewallSource::Missing => unreachable!(),
    };

    match write_res {
        Ok((files_written, bytes_written)) => Ok(InstallReport {
            files_written,
            bytes_written,
            target_dir,
            backup_dir,
        }),
        Err(err) => {
            if let Some(bk) = backup_dir {
                let _ = fs::remove_dir_all(&target_dir);
                let _ = fs::rename(&bk, &target_dir);
            }
            Err(err)
        }
    }
}

fn safe_rel_path(rel_posix: &str, lang: Lang) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for part in rel_posix.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        let path_part = Path::new(part);
        for comp in path_part.components() {
            match comp {
                Component::Normal(s) => out.push(s),
                _ => {
                    return Err(match lang {
                        Lang::Ru => {
                            format!("Небезопасный относительный путь в ресурсах: {}", rel_posix)
                        }
                        Lang::En => format!("Unsafe relative path in assets: {}", rel_posix),
                    });
                }
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(match lang {
            Lang::Ru => format!("Пустой путь в ресурсах: {}", rel_posix),
            Lang::En => format!("Empty path in assets: {}", rel_posix),
        });
    }
    Ok(out)
}

fn write_embedded_files(target_dir: &Path, lang: Lang) -> Result<(usize, u64), String> {
    fs::create_dir_all(target_dir).map_err(|e| err_create_dir(target_dir, &e, lang))?;

    let mut files_written = 0usize;
    let mut bytes_written = 0u64;

    for &(rel_posix, bytes) in EMBEDDED_FIREWALL_FILES {
        let rel = safe_rel_path(rel_posix, lang)?;
        let dest = target_dir.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| err_create_dir(parent, &e, lang))?;
        }
        fs::write(&dest, bytes).map_err(|e| match lang {
            Lang::Ru => format!(
                "Не удалось записать {} (возможно, файл занят Titan Quest): {}",
                dest.display(),
                e
            ),
            Lang::En => format!(
                "Failed to write {} (Titan Quest may be using the file): {}",
                dest.display(),
                e
            ),
        })?;
        files_written += 1;
        bytes_written += bytes.len() as u64;
    }

    Ok((files_written, bytes_written))
}

fn write_external_files(
    src_dir: &Path,
    target_dir: &Path,
    lang: Lang,
) -> Result<(usize, u64), String> {
    fs::create_dir_all(target_dir).map_err(|e| err_create_dir(target_dir, &e, lang))?;

    let mut list = Vec::new();
    collect_external_files(src_dir, src_dir, 0, &mut list);
    list.sort_by(|a, b| a.0.cmp(&b.0));

    let mut files_written = 0usize;
    let mut bytes_written = 0u64;

    for (rel, src_file) in list {
        let dest = target_dir.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| err_create_dir(parent, &e, lang))?;
        }
        let copied = fs::copy(&src_file, &dest).map_err(|e| match lang {
            Lang::Ru => format!(
                "Не удалось скопировать {} -> {}: {}",
                src_file.display(),
                dest.display(),
                e
            ),
            Lang::En => format!(
                "Failed to copy {} -> {}: {}",
                src_file.display(),
                dest.display(),
                e
            ),
        })?;
        files_written += 1;
        bytes_written += copied;
    }

    Ok((files_written, bytes_written))
}

fn should_skip_dir(name: &str, depth: usize) -> bool {
    depth == 0 && name.to_ascii_lowercase().starts_with("backup")
}

fn should_skip_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".bak") || lower == "thumbs.db" || lower == "desktop.ini"
}

fn collect_external_files(
    root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<(PathBuf, PathBuf)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if should_skip_dir(&name, depth) {
                continue;
            }
            collect_external_files(root, &path, depth + 1, out);
        } else if path.is_file() && !should_skip_file(&name) {
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            out.push((rel.to_path_buf(), path));
        }
    }
}

fn count_files(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total += count_files(&path);
        } else if path.is_file() {
            total += 1;
        }
    }
    total
}

pub fn open_folder_in_explorer(path: &Path, lang: Lang) -> Result<(), String> {
    let mut target = path.to_path_buf();
    while !target.exists() {
        if let Some(parent) = target.parent() {
            target = parent.to_path_buf();
        } else {
            let msg = lang.tr(
                "Не удалось найти существующую родительскую папку",
                "Failed to find an existing parent folder",
            );
            return Err(msg.to_string());
        }
    }

    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&target)
            .spawn()
            .map_err(|e| match lang {
                Lang::Ru => format!("Не удалось открыть Проводник: {}", e),
                Lang::En => format!("Failed to open File Explorer: {}", e),
            })?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err(match lang {
            Lang::Ru => format!(
                "Открытие папки поддерживается только на Windows ({})",
                target.display()
            ),
            Lang::En => format!(
                "Opening folders is supported on Windows only ({})",
                target.display()
            ),
        })
    }
}

pub fn open_file_or_folder_in_explorer(path: &Path, lang: Lang) -> Result<(), String> {
    if !path.is_file() {
        return open_folder_in_explorer(path, lang);
    }

    #[cfg(windows)]
    {
        let select_arg = format!("/select,{}", path.display());
        std::process::Command::new("explorer.exe")
            .arg(select_arg)
            .spawn()
            .map_err(|e| match lang {
                Lang::Ru => format!("Не удалось открыть Проводник: {}", e),
                Lang::En => format!("Failed to open File Explorer: {}", e),
            })?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err(match lang {
            Lang::Ru => format!(
                "Открытие файла поддерживается только на Windows ({})",
                path.display()
            ),
            Lang::En => format!(
                "Opening files is supported on Windows only ({})",
                path.display()
            ),
        })
    }
}

pub fn format_bytes(bytes: u64, lang: Lang) -> String {
    if bytes < 1024 {
        format!("{} {}", bytes, lang.tr("Б", "B"))
    } else if bytes < 1024 * 1024 {
        format!("{:.1} {}", (bytes as f64) / 1024.0, lang.tr("КБ", "KB"))
    } else {
        format!(
            "{:.2} {}",
            (bytes as f64) / (1024.0 * 1024.0),
            lang.tr("МБ", "MB")
        )
    }
}
