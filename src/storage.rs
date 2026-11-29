use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

// Keep the existing recovery location when renaming the app.
pub fn draft_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support/Plain/draft.txt"))
}

pub fn preserve_conflict(path: &Path, draft: &str, disk: &str) -> io::Result<PathBuf> {
    let root = draft_path().ok_or_else(|| io::Error::other("Home directory unavailable"))?;
    let root = root.parent().unwrap().join("conflicts");
    fs::create_dir_all(&root)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let folder = root.join(format!("{nonce}"));
    fs::create_dir(&folder)?;
    atomic_write(&folder.join("typeit-draft.txt"), draft.as_bytes())?;
    atomic_write(&folder.join("disk-version.txt"), disk.as_bytes())?;
    atomic_write(
        &folder.join("source-path.txt"),
        path.to_string_lossy().as_bytes(),
    )?;
    Ok(folder)
}

// Write beside the destination, then rename: a failed write leaves the original intact.
pub fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let target = if path.is_symlink() {
        fs::canonicalize(path)?
    } else {
        path.to_path_buf()
    };
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temporary = parent.join(format!(".plain-{}-{nonce}.tmp", std::process::id()));
    let result = (|| {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        if let Ok(metadata) = fs::metadata(&target) {
            file.set_permissions(metadata.permissions())?;
        }
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&temporary, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_exact_utf8_and_preserves_original_on_failure() {
        let dir = std::env::temp_dir().join(format!("plain-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("writing.txt");
        atomic_write(&path, b"original").unwrap();
        let text = "# Văn bản thuần\n**Không định dạng**\n";
        atomic_write(&path, text.as_bytes()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(atomic_write(&dir, b"cannot replace a directory").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
