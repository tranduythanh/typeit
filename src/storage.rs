use crate::{mode::Mode, sync::Contents};
use objc2_foundation::{
    NSData, NSDictionary, NSPropertyListFormat, NSPropertyListReadOptions,
    NSPropertyListSerialization, NSString, ns_string,
};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub mode: Option<Mode>,
    pub path: Option<PathBuf>,
    pub contents: Contents,
}

pub fn session_path() -> Option<PathBuf> {
    draft_path().map(|p| p.with_file_name("session.plist"))
}

pub fn save_session(path: &Path, session: &Session) -> io::Result<()> {
    let mut keys = vec![ns_string!("version"), ns_string!("text")];
    let mut values = vec![
        NSString::from_str("1"),
        NSString::from_str(&session.contents.text),
    ];
    if let Some(mode) = session.mode {
        keys.push(ns_string!("mode"));
        values.push(NSString::from_str(mode.name()));
    }
    if let Some(file) = &session.path {
        keys.push(ns_string!("path"));
        values.push(NSString::from_str(&file.to_string_lossy()));
    }
    if let Some(baseline) = &session.contents.baseline {
        keys.push(ns_string!("baseline"));
        values.push(NSString::from_str(baseline));
    }
    let refs: Vec<_> = values.iter().map(|s| &**s).collect();
    let plist = NSDictionary::from_slices(&keys, &refs);
    // The property list contains only string keys and string values.
    let data = unsafe {
        NSPropertyListSerialization::dataWithPropertyList_format_options_error(
            &plist,
            NSPropertyListFormat::BinaryFormat_v1_0,
            0,
        )
    }
    .map_err(|e| io::Error::other(e.to_string()))?;
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| io::Error::other("Session directory unavailable"))?,
    )?;
    atomic_write(path, &data.to_vec())
}

pub fn load_session(path: &Path) -> io::Result<Session> {
    let data = NSData::with_bytes(&fs::read(path)?);
    // No format output is needed; the parser returns immutable objects.
    let plist = unsafe {
        NSPropertyListSerialization::propertyListWithData_options_format_error(
            &data,
            NSPropertyListReadOptions::Immutable,
            std::ptr::null_mut(),
        )
    }
    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid typeit session");
    let dictionary = plist.downcast_ref::<NSDictionary>().ok_or_else(invalid)?;
    let string = |key: &NSString| -> io::Result<Option<String>> {
        dictionary
            .objectForKey(key)
            .map(|v| {
                v.downcast_ref::<NSString>()
                    .map(|s| s.to_string())
                    .ok_or_else(invalid)
            })
            .transpose()
    };
    if string(ns_string!("version"))?.as_deref() != Some("1") {
        return Err(invalid());
    }
    let text = string(ns_string!("text"))?.ok_or_else(invalid)?;
    let path = string(ns_string!("path"))?.map(PathBuf::from);
    let baseline = string(ns_string!("baseline"))?;
    if path.is_some() != baseline.is_some()
        || path
            .as_ref()
            .is_some_and(|p| !p.is_absolute() || p.as_os_str().as_encoded_bytes().contains(&0))
    {
        return Err(invalid());
    }
    let mode = string(ns_string!("mode"))?
        .map(|s| Mode::parse(&s).ok_or_else(invalid))
        .transpose()?;
    Ok(Session {
        mode,
        path,
        contents: Contents { text, baseline },
    })
}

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
    use crate::sync::Change;

    #[test]
    fn session_round_trip_preserves_file_and_unsaved_draft_for_conflict_detection() {
        let dir = std::env::temp_dir().join(format!("typeit-session-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.plist");
        let mut session = Session {
            mode: Some(Mode::Markdown),
            path: Some(dir.join("Việt Nam.txt")),
            contents: Contents {
                text: "draft 🙂\n".into(),
                baseline: Some("original\n".into()),
            },
        };
        save_session(&path, &session).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let restored = load_session(&path).unwrap();
        assert_eq!(restored, session);
        assert_eq!(restored.contents.change("original\n"), Change::Unchanged);
        assert_eq!(restored.contents.change("external edit"), Change::Conflict);
        assert_eq!(restored.contents.change("draft 🙂\n"), Change::MatchesDraft);
        session.contents.text = "original\n".into();
        save_session(&path, &session).unwrap();
        assert_eq!(
            load_session(&path)
                .unwrap()
                .contents
                .change("external edit"),
            Change::Reload
        );
        // An intentionally empty edit must not fall back to the saved text.
        session.contents.text.clear();
        save_session(&path, &session).unwrap();
        assert!(load_session(&path).unwrap().contents.has_changes());
        // Older sessions have no mode; loading them must still preserve their text.
        session.mode = None;
        save_session(&path, &session).unwrap();
        assert_eq!(load_session(&path).unwrap().mode, None);
        session = Session::default();
        save_session(&path, &session).unwrap();
        assert_eq!(load_session(&path).unwrap(), session);
        session.contents.text = "untitled draft".into();
        save_session(&path, &session).unwrap();
        assert_eq!(load_session(&path).unwrap(), session);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_session_data_is_rejected_without_modifying_it() {
        let dir =
            std::env::temp_dir().join(format!("typeit-invalid-session-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.plist");
        for data in [
            b"truncated plist".as_slice(),
            b"<plist version=\"1.0\"><dict><key>version</key><string>1</string><key>text</key><string>draft</string><key>mode</key><string>Unknown</string></dict></plist>",
            b"<plist version=\"1.0\"><dict><key>version</key><string>1</string><key>text</key><integer>42</integer></dict></plist>",
            b"<plist version=\"1.0\"><dict><key>version</key><string>1</string><key>text</key><string>draft</string><key>path</key><string>/tmp/test.txt</string></dict></plist>",
        ] {
            atomic_write(&path, data).unwrap();
            assert_eq!(load_session(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read(&path).unwrap(), data);
        }
        fs::remove_dir_all(dir).unwrap();
    }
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
