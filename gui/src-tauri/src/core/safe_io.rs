use std::fs::{self, Metadata, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Normalize a path for equality comparison even if the final file does not yet exist.
pub fn normalize_path_for_compare(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    if let Ok(canon) = fs::canonicalize(&abs) {
        return canon;
    }
    if let (Some(parent), Some(name)) = (abs.parent(), abs.file_name()) {
        if let Ok(canon_parent) = fs::canonicalize(parent) {
            return canon_parent.join(name);
        }
    }
    abs
}

pub fn paths_refer_to_same_location(a: &Path, b: &Path) -> bool {
    let na = normalize_path_for_compare(a);
    let nb = normalize_path_for_compare(b);
    #[cfg(windows)]
    {
        na.to_string_lossy().to_lowercase() == nb.to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        na == nb
    }
}

fn same_file_identity(meta: &Metadata, protected: &Path) -> bool {
    let Ok(p_meta) = fs::metadata(protected) else {
        return false;
    };
    #[cfg(unix)]
    {
        meta.dev() == p_meta.dev() && meta.ino() == p_meta.ino()
    }
    #[cfg(not(unix))]
    {
        let _ = (meta, p_meta);
        false
    }
}

fn check_not_protected(target: &Path, target_meta: Option<&Metadata>, protected_paths: &[&Path]) -> Result<(), String> {
    for &protected in protected_paths {
        if let Some(m) = target_meta {
            if same_file_identity(m, protected) {
                return Err(format!("拒绝覆盖输入文件自身：{}", target.display()));
            }
        }
        if paths_refer_to_same_location(target, protected) {
            return Err(format!("拒绝覆盖输入文件自身：{}", target.display()));
        }
    }
    Ok(())
}

fn check_existing_regular_no_links(path: &Path, meta: &Metadata) -> Result<(), String> {
    if meta.file_type().is_symlink() {
        return Err(format!("拒绝写入符号链接目标：{}", path.display()));
    }
    if !meta.is_file() {
        return Err(format!("拒绝写入非常规文件目标：{}", path.display()));
    }
    #[cfg(unix)]
    if meta.nlink() > 1 {
        return Err(format!("拒绝覆盖存在多个硬链接的目标文件：{}", path.display()));
    }
    Ok(())
}

fn create_unique_temp_in(dir: &Path, prefix: &str) -> Result<(fs::File, PathBuf), String> {
    let pid = std::process::id();
    for _ in 0..64 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!("{}{}-{}-{}.tmp", prefix, pid, nanos, seq));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((file, candidate)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "无法在目录 {} 创建临时文件：{}",
                    dir.display(),
                    e
                ))
            }
        }
    }
    Err(format!("无法在目录 {} 分配唯一临时文件名", dir.display()))
}

/// Safe atomic file writer mirroring `tools/efw_pack.py::safe_output_for_write`.
///
/// - Refuses symlinks, non-regular files, multi-hardlink targets, and protected input files.
/// - When `overwrite == false`, fails if destination already exists and removes partial file on write error.
/// - When `overwrite == true`, writes to a temp file in the same directory and atomically replaces only after flush.
pub fn safe_write_file(
    path: &Path,
    data: &[u8],
    overwrite: bool,
    protected_paths: &[&Path],
) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err(format!("输出目录不存在：{}", parent.display()));
    }

    let existing = match fs::symlink_metadata(path) {
        Ok(m) => Some(m),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("无法检查输出路径 {}：{}", path.display(), e)),
    };

    if let Some(ref meta) = existing {
        if meta.file_type().is_symlink() {
            return Err(format!("拒绝写入符号链接目标：{}", path.display()));
        }
        if !overwrite {
            return Err(format!(
                "目标文件已存在（如需替换请开启覆盖开关）：{}",
                path.display()
            ));
        }
        check_existing_regular_no_links(path, meta)?;
        check_not_protected(path, Some(meta), protected_paths)?;
    } else {
        check_not_protected(path, None, protected_paths)?;
    }

    if !overwrite {
        // O_CREAT | O_EXCL does not follow symlinks on POSIX.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    format!(
                        "目标文件已存在（如需替换请开启覆盖开关）：{}",
                        path.display()
                    )
                } else {
                    format!("无法创建输出文件 {}：{}", path.display(), e)
                }
            })?;

        if let Err(e) = file.write_all(data).and_then(|_| file.flush()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(format!("写入输出文件 {} 失败：{}", path.display(), e));
        }
        return Ok(());
    }

    let (mut tmp_file, tmp_path) = create_unique_temp_in(parent, ".ecat-efw-")?;

    let write_res = (|| -> Result<(), String> {
        #[cfg(unix)]
        if let Some(ref orig) = existing {
            let _ = fs::set_permissions(&tmp_path, orig.permissions());
        }
        tmp_file
            .write_all(data)
            .and_then(|_| tmp_file.flush())
            .map_err(|e| format!("写入临时文件失败：{}", e))?;
        drop(tmp_file);

        if let Some(ref orig) = existing {
            let current = fs::symlink_metadata(path)
                .map_err(|e| format!("目标文件在写入期间发生变化：{}", e))?;
            check_existing_regular_no_links(path, &current)?;
            #[cfg(unix)]
            if current.dev() != orig.dev() || current.ino() != orig.ino() {
                return Err(format!("目标文件在写入期间被外部替换：{}", path.display()));
            }
            let _ = orig;
            fs::rename(&tmp_path, path)
                .map_err(|e| format!("原子替换输出文件 {} 失败：{}", path.display(), e))?;
        } else {
            #[cfg(unix)]
            {
                match fs::hard_link(&tmp_path, path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&tmp_path);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        return Err(format!(
                            "写入期间目标路径已出现其他文件：{}",
                            path.display()
                        ));
                    }
                    Err(_) => {
                        if fs::symlink_metadata(path).is_ok() {
                            return Err(format!(
                                "写入期间目标路径已出现其他文件：{}",
                                path.display()
                            ));
                        }
                        fs::rename(&tmp_path, path).map_err(|e| {
                            format!("发布输出文件 {} 失败：{}", path.display(), e)
                        })?;
                    }
                }
            }
            #[cfg(not(unix))]
            {
                if fs::symlink_metadata(path).is_ok() {
                    return Err(format!(
                        "写入期间目标路径已出现其他文件：{}",
                        path.display()
                    ));
                }
                fs::rename(&tmp_path, path)
                    .map_err(|e| format!("发布输出文件 {} 失败：{}", path.display(), e))?;
            }
        }
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Strictly create a brand-new file; NEVER overwrites an existing path (used for public keys).
pub fn write_new_file_strict(
    path: &Path,
    data: &[u8],
    protected_paths: &[&Path],
) -> Result<(), String> {
    if fs::symlink_metadata(path).is_ok() {
        return Err(format!(
            "拒绝覆盖已存在的公钥输出文件（请指定新路径）：{}",
            path.display()
        ));
    }
    safe_write_file(path, data, false, protected_paths)
}

/// Atomic idempotent write (used by `esi2sii` and internal config persistence):
/// creates parent directories if requested, skips rewriting if bytes are identical.
pub fn write_idempotent_atomic(
    path: &Path,
    data: &[u8],
    create_parents: bool,
    protected_paths: &[&Path],
) -> Result<bool, String> {
    if create_parents {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("无法创建目录 {}：{}", parent.display(), e))?;
            }
        }
    }

    if let Ok(meta) = fs::symlink_metadata(path) {
        check_existing_regular_no_links(path, &meta)?;
        check_not_protected(path, Some(&meta), protected_paths)?;
        if let Ok(existing_bytes) = fs::read(path) {
            if existing_bytes == data {
                return Ok(false);
            }
        }
        safe_write_file(path, data, true, protected_paths)?;
        return Ok(true);
    }

    safe_write_file(path, data, false, protected_paths)?;
    Ok(true)
}
