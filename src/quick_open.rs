use crate::{color, rect, sidebar::FileTable};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSIndexSet, NSNotification, NSObject, NSObjectProtocol, NSRunLoop, NSSize,
    NSString, NSTimer, ns_string,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
};

// Rank a contiguous name match ahead of a scattered (VS Code-style) abbreviation.
fn rank(name: &str, query: &str) -> Option<usize> {
    if query.is_empty() || name.starts_with(query) {
        return Some(0);
    }
    if name.contains(query) {
        return Some(1);
    }
    let mut chars = name.chars();
    query
        .chars()
        .all(|wanted| chars.any(|c| c == wanted))
        .then_some(2)
}

fn search_key(s: &str) -> String {
    NSString::from_str(s)
        .decomposedStringWithCanonicalMapping()
        .to_string()
        .to_lowercase()
}

enum Scan {
    File(PathBuf),
    Done(usize),
}

fn scan(root: &Path, cancel: &AtomicBool, send: &SyncSender<Scan>) {
    let mut folders = vec![root.to_owned()];
    let mut unreadable = 0;
    while let Some(folder) = folders.pop() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(_) => {
                unreadable += 1;
                continue;
            }
        };
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let Ok(entry) = entry else {
                unreadable += 1;
                continue;
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                unreadable += 1;
                continue;
            };
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file()
                && entry.path().extension().is_some_and(|s| {
                    matches!(s.to_string_lossy().to_lowercase().as_str(), "txt" | "md")
                })
                && send.send(Scan::File(entry.path())).is_err()
            {
                return;
            }
            // Symlinks are not followed, so directory cycles cannot trap the scanner.
        }
    }
    let _ = send.send(Scan::Done(unreadable));
}

struct Entry {
    path: PathBuf,
    label: String,
    name: String,
}
struct Ui {
    panel: Retained<NSPanel>,
    query: Retained<NSTextField>,
    table: Retained<FileTable>,
    status: Retained<NSTextField>,
}
struct State {
    root: PathBuf,
    incoming: Receiver<Scan>,
    entries: RefCell<Vec<Entry>>,
    results: RefCell<Vec<usize>>,
    selected: RefCell<Option<PathBuf>>,
    done: Cell<bool>,
    unreadable: Cell<usize>,
    ui: OnceCell<Ui>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Picker;
    unsafe impl NSObjectProtocol for Picker {}
    unsafe impl NSWindowDelegate for Picker {
        #[unsafe(method(windowShouldClose:))]
        fn should_close(&self, _: &NSWindow) -> bool {
            self.cancel(sel!(cancelOperation:), None);
            false
        }
    }
    unsafe impl NSTableViewDataSource for Picker {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _: &NSTableView) -> isize { self.ivars().results.borrow().len() as isize }
        #[unsafe(method_id(tableView:objectValueForTableColumn:row:))]
        fn value(&self, _: &NSTableView, _: Option<&NSTableColumn>, row: isize) -> Option<Retained<AnyObject>> {
            usize::try_from(row).ok().and_then(|row| self.ivars().results.borrow().get(row).map(|&i| NSString::from_str(&self.ivars().entries.borrow()[i].label).into_super().into_super()))
        }
    }
    unsafe impl NSControlTextEditingDelegate for Picker {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, _: &NSNotification) { self.filter(); }
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _: &NSControl, _: &NSTextView, command: Sel) -> bool { self.handle_command(command) }
    }
    unsafe impl NSTextFieldDelegate for Picker {}
    impl Picker {
        #[unsafe(method(pollFiles:))]
        fn poll(&self, _: &NSTimer) {
            let mut changed = false;
            for message in self.ivars().incoming.try_iter().take(1000) {
                match message {
                    Scan::File(path) => {
                        let label = path.strip_prefix(&self.ivars().root).unwrap_or(&path).to_string_lossy().into_owned();
                        let name = search_key(&path.file_name().unwrap_or_default().to_string_lossy());
                        self.ivars().entries.borrow_mut().push(Entry { path, label, name });
                    }
                    Scan::Done(unreadable) => { self.ivars().done.set(true); self.ivars().unreadable.set(unreadable); }
                }
                changed = true;
            }
            if changed { self.filter(); }
        }
        #[unsafe(method(openSelected:))]
        fn open_selected(&self, _: Option<&AnyObject>) {
            let row = self.ui().table.selectedRow();
            if let Some(i) = usize::try_from(row).ok().and_then(|row| self.ivars().results.borrow().get(row).copied()) {
                *self.ivars().selected.borrow_mut() = Some(self.ivars().entries.borrow()[i].path.clone());
                NSApplication::sharedApplication(self.mtm()).stopModal();
            }
        }
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _: Option<&AnyObject>) { NSApplication::sharedApplication(self.mtm()).stopModal(); }
    }
);

impl Picker {
    fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("picker UI ready")
    }
    fn handle_command(&self, command: Sel) -> bool {
        if command == sel!(cancelOperation:) {
            self.cancel(sel!(cancelOperation:), None);
        } else if command == sel!(insertNewline:) {
            self.open_selected(sel!(openSelected:), None);
        } else if command == sel!(moveDown:) || command == sel!(moveUp:) {
            let count = self.ivars().results.borrow().len() as isize;
            if count > 0 {
                let delta = if command == sel!(moveDown:) { 1 } else { -1 };
                let row = (self.ui().table.selectedRow() + delta).clamp(0, count - 1);
                self.ui().table.selectRowIndexes_byExtendingSelection(
                    &NSIndexSet::indexSetWithIndex(row as usize),
                    false,
                );
                self.ui().table.scrollRowToVisible(row);
            }
        } else {
            return false;
        }
        true
    }

    fn filter(&self) {
        let ui = self.ui();
        let selected = usize::try_from(ui.table.selectedRow())
            .ok()
            .and_then(|r| self.ivars().results.borrow().get(r).copied());
        let query = search_key(ui.query.stringValue().to_string().trim());
        let entries = self.ivars().entries.borrow();
        let mut matches: Vec<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| rank(&e.name, &query).map(|score| (score, i)))
            .collect();
        matches.sort_by(|(a, i), (b, j)| {
            a.cmp(b)
                .then_with(|| entries[*i].name.cmp(&entries[*j].name))
                .then_with(|| entries[*i].label.cmp(&entries[*j].label))
        });
        let total = matches.len();
        let results: Vec<_> = matches.into_iter().take(100).map(|(_, i)| i).collect();
        let row = selected
            .and_then(|i| results.iter().position(|&r| r == i))
            .unwrap_or(0);
        *self.ivars().results.borrow_mut() = results;
        drop(entries);
        ui.table.reloadData();
        if total > 0 {
            ui.table
                .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
        }
        let count = if total == 0 {
            "No matching files".into()
        } else if total > 100 {
            format!("100 of {total} matches")
        } else {
            format!("{total} {}", if total == 1 { "file" } else { "files" })
        };
        let state = if !self.ivars().done.get() {
            " · Scanning…".into()
        } else if self.ivars().unreadable.get() > 0 {
            format!(
                " · {} unreadable items skipped",
                self.ivars().unreadable.get()
            )
        } else {
            String::new()
        };
        ui.status.setStringValue(&NSString::from_str(&format!(
            "{count}{state} · ↑↓ select · Enter open · Esc close"
        )));
    }

    fn build(&self, dark: bool) {
        let mtm = self.mtm();
        let panel = {
            NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(mtm),
                rect(0.0, 0.0, 640.0, 400.0),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe {
            panel.setReleasedWhenClosed(false);
            panel.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        panel.setTitle(ns_string!("Go to File"));
        let content = panel.contentView().expect("picker content");
        let query = NSTextField::textFieldWithString(ns_string!(""), mtm);
        query.setFrame(rect(18.0, 350.0, 604.0, 30.0));
        query.setFont(Some(&NSFont::systemFontOfSize(17.0)));
        query.setPlaceholderString(Some(ns_string!("Search .txt and .md files by name…")));
        query.setAccessibilityLabel(Some(ns_string!("Search files by name")));
        unsafe {
            query.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        let folder = NSTextField::labelWithString(
            &NSString::from_str(&self.ivars().root.to_string_lossy()),
            mtm,
        );
        folder.setFrame(rect(18.0, 324.0, 604.0, 18.0));
        folder.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        folder.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        let scroll =
            NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(12.0, 42.0, 616.0, 274.0));
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setBorderType(NSBorderType::NoBorder);
        let this = FileTable::alloc(mtm).set_ivars(());
        let table: Retained<FileTable> =
            unsafe { msg_send![super(this), initWithFrame: rect(0.0,0.0,616.0,274.0)] };
        table.setHeaderView(None);
        table.setRowHeight(30.0);
        table.setIntercellSpacing(NSSize::new(0.0, 0.0));
        table.setColumnAutoresizingStyle(
            NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle,
        );
        table.setAccessibilityLabel(Some(ns_string!("Matching files")));
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("path"));
        column.setWidth(596.0);
        column.setEditable(false);
        let cell = NSTextFieldCell::initTextCell(NSTextFieldCell::alloc(mtm), ns_string!(""));
        cell.setFont(Some(&NSFont::systemFontOfSize(14.0)));
        cell.setEditable(false);
        cell.setWraps(false);
        cell.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        unsafe {
            column.setDataCell(&cell);
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setDoubleAction(Some(sel!(openSelected:)));
        }
        table.addTableColumn(&column);
        scroll.setDocumentView(Some(&table));
        let status = NSTextField::labelWithString(ns_string!("Scanning…"), mtm);
        status.setFrame(rect(18.0, 12.0, 604.0, 18.0));
        status.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        status.setAccessibilityLabel(Some(ns_string!("File search status")));
        let paper = color(if dark { 0x363b40 } else { 0xffffff });
        let ink = color(if dark { 0xb8bfc6 } else { 0x333333 });
        panel.setBackgroundColor(Some(&paper));
        scroll.setBackgroundColor(&paper);
        table.setBackgroundColor(&paper);
        cell.setTextColor(Some(&ink));
        folder.setTextColor(Some(&ink));
        status.setTextColor(Some(&ink));
        for view in [&*query as &NSView, &folder, &scroll, &status] {
            content.addSubview(view);
        }
        self.ivars()
            .ui
            .set(Ui {
                panel,
                query,
                table,
                status,
            })
            .ok()
            .expect("picker initialized once");
    }
}

pub fn choose(mtm: MainThreadMarker, root: &Path, dark: bool) -> io::Result<Option<PathBuf>> {
    fs::read_dir(root)?;
    let (send, incoming) = mpsc::sync_channel(256);
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    let worker_root = root.to_owned();
    std::thread::Builder::new()
        .name("file-search".into())
        .spawn(move || scan(&worker_root, &worker_cancel, &send))?;
    let picker = Picker::alloc(mtm).set_ivars(State {
        root: root.to_owned(),
        incoming,
        entries: RefCell::new(Vec::new()),
        results: RefCell::new(Vec::new()),
        selected: RefCell::new(None),
        done: Cell::new(false),
        unreadable: Cell::new(0),
        ui: OnceCell::new(),
    });
    let picker: Retained<Picker> = unsafe { msg_send![super(picker), init] };
    picker.build(dark);
    let timer = unsafe {
        NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
            0.1,
            &picker,
            sel!(pollFiles:),
            None,
            true,
        )
    };
    // The scanner must keep delivering results while AppKit runs the modal picker loop.
    unsafe {
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSModalPanelRunLoopMode);
    }
    let ui = picker.ui();
    ui.panel.center();
    ui.panel.makeKeyAndOrderFront(None);
    ui.panel.makeFirstResponder(Some(&ui.query));
    NSApplication::sharedApplication(mtm).runModalForWindow(&ui.panel);
    cancel.store(true, Ordering::Relaxed);
    timer.invalidate();
    ui.panel.orderOut(None);
    Ok(picker.ivars().selected.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranks_names_with_case_unicode_and_scattered_letters() {
        assert_eq!(rank("notes.txt", "note"), Some(0));
        assert_eq!(rank("meeting-notes.txt", "notes"), Some(1));
        assert_eq!(rank("meeting-notes.txt", "mnt"), Some(2));
        assert_eq!(rank("notes.txt", "missing"), None);
        assert_eq!(rank("notes.txt", ""), Some(0));
        assert_eq!(
            search_key("Việt Nam.MD"),
            search_key("Vie\u{0323}\u{0302}t Nam.md")
        );
    }
    #[test]
    fn scans_only_txt_md_recursively_without_hidden_files_or_symlink_cycles() {
        let root = std::env::temp_dir().join(format!("typeit-search-{}", std::process::id()));
        fs::create_dir_all(root.join("notes")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        for name in [
            "hello.txt",
            "notes/Việt.MD",
            "other.text",
            "other.markdown",
            "none",
            "photo.png",
            ".secret.txt",
            ".hidden/test.md",
        ] {
            fs::write(root.join(name), b"synthetic").unwrap();
        }
        std::os::unix::fs::symlink(&root, root.join("notes/loop")).unwrap();
        let (send, recv) = mpsc::sync_channel(20);
        scan(&root, &AtomicBool::new(false), &send);
        let mut paths: Vec<_> = recv
            .try_iter()
            .filter_map(|e| {
                if let Scan::File(p) = e {
                    Some(p.strip_prefix(&root).unwrap().to_owned())
                } else {
                    None
                }
            })
            .collect();
        paths.sort();
        assert_eq!(
            paths,
            [PathBuf::from("hello.txt"), PathBuf::from("notes/Việt.MD")]
        );
        scan(&root, &AtomicBool::new(true), &send);
        assert!(recv.try_recv().is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
