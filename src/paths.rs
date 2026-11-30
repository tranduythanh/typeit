use std::path::{Component, Path, PathBuf};

pub fn relative_path(path: &Path, base: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || !base.is_absolute() {
        return None;
    }
    let target: Vec<_> = path.components().collect();
    let base: Vec<_> = base.components().collect();
    // File URLs and folder panels provide absolute, normalized paths.
    if target
        .iter()
        .chain(&base)
        .any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    let common = target.iter().zip(&base).take_while(|(a, b)| a == b).count();
    let mut relative = PathBuf::new();
    for _ in &base[common..] {
        relative.push("..");
    }
    relative.extend(&target[common..]);
    if relative.as_os_str().is_empty() {
        relative.push(".");
    }
    Some(relative)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_use_folder_components_and_preserve_unicode_and_spaces() {
        for (path, base, expected) in [
            (
                "/writing/notes/Việt Nam.txt",
                "/writing",
                "notes/Việt Nam.txt",
            ),
            ("/writing/SoP-self.md", "/writing", "SoP-self.md"),
            ("/writing/SoP-self.md", "/writing/notes", "../SoP-self.md"),
            (
                "/writing-other/file.txt",
                "/writing",
                "../writing-other/file.txt",
            ),
            ("/writing/file.txt", "/", "writing/file.txt"),
            ("/writing", "/writing", "."),
        ] {
            assert_eq!(
                relative_path(Path::new(path), Path::new(base)),
                Some(PathBuf::from(expected))
            );
        }
        assert!(relative_path(Path::new("file.txt"), Path::new("/writing")).is_none());
        assert!(relative_path(Path::new("/writing/../file.txt"), Path::new("/writing")).is_none());
    }
}
