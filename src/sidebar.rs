use crate::{color, rect};
use objc2::{
    MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
};
use objc2_app_kit::*;
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSSize, NSString, ns_string};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const WIDTH: f64 = 240.0;

define_class!(
    #[unsafe(super(NSTableView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct FileTable;

    unsafe impl NSObjectProtocol for FileTable {}

    impl FileTable {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let key = event.charactersIgnoringModifiers().map(|s| s.to_string());
            if matches!(key.as_deref(), Some("\r" | "\u{3}")) {
                unsafe { self.sendAction_to(self.doubleAction(), self.target().as_deref()); }
            } else if key.as_deref() == Some("\u{1b}") && self.target().is_some_and(|t| unsafe { msg_send![&*t, respondsToSelector: objc2::sel!(cancelOperation:)] }) {
                unsafe { self.sendAction_to(Some(objc2::sel!(cancelOperation:)), self.target().as_deref()); }
            } else {
                unsafe { let _: () = msg_send![super(self), keyDown: event]; }
            }
        }
    }
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub directory: bool,
}

impl Entry {
    pub fn title(&self) -> String {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        format!("{} {name}", if self.directory { "▸" } else { "  " })
    }
}

pub fn read_folder(path: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(path)? {
        let item = item?;
        let path = item.path();
        if item.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let directory = path.is_dir();
        let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase());
        if directory
            || (path.is_file()
                && matches!(
                    extension.as_deref(),
                    None | Some("txt" | "text" | "md" | "markdown")
                ))
        {
            entries.push(Entry { path, directory });
        }
    }
    entries.sort_by_key(|e| {
        (
            !e.directory,
            e.path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase(),
        )
    });
    Ok(entries)
}

pub struct Ui {
    pub panel: Retained<NSBox>,
    pub table: Retained<FileTable>,
    pub folder: Retained<NSTextField>,
    pub hint: Retained<NSTextField>,
    pub up: Retained<NSButton>,
    heading: Retained<NSTextField>,
    scroll: Retained<NSScrollView>,
    choose: Retained<NSButton>,
    cell: Retained<NSTextFieldCell>,
}

impl Ui {
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        source: &ProtocolObject<dyn NSTableViewDataSource>,
    ) -> Self {
        let panel = NSBox::initWithFrame(NSBox::alloc(mtm), rect(0.0, 0.0, WIDTH, 760.0));
        panel.setBoxType(NSBoxType::Custom);
        panel.setTitlePosition(NSTitlePosition::NoTitle);
        panel.setBorderWidth(0.0);
        panel.setCornerRadius(0.0);
        panel.setContentViewMargins(NSSize::new(0.0, 0.0));
        let content = panel.contentView().expect("sidebar content view");
        let heading = NSTextField::labelWithString(ns_string!("FILES"), mtm);
        heading.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        let folder = NSTextField::labelWithString(ns_string!("No folder open"), mtm);
        folder.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        let hint = NSTextField::labelWithString(ns_string!("Choose a folder to get started."), mtm);
        hint.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        hint.setAlignment(NSTextAlignment::Center);
        let up = icon_button(
            mtm,
            target,
            "Parent Folder",
            "arrow.up",
            objc2::sel!(parentFolder:),
        );
        let choose = unsafe {
            NSButton::buttonWithTitle_target_action(
                ns_string!("Choose Folder…"),
                Some(target),
                Some(objc2::sel!(chooseFolder:)),
                mtm,
            )
        };
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            rect(8.0, 48.0, WIDTH - 16.0, 636.0),
        );
        scroll.setBorderType(NSBorderType::NoBorder);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        let this = FileTable::alloc(mtm).set_ivars(());
        let table: Retained<FileTable> =
            unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH - 16.0, 636.0)] };
        table.setHeaderView(None);
        table.setRowHeight(30.0);
        table.setIntercellSpacing(NSSize::new(0.0, 0.0));
        table.setColumnAutoresizingStyle(
            NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle,
        );
        table.setAccessibilityLabel(Some(ns_string!("Folder files")));
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("file"));
        column.setWidth(WIDTH - 16.0);
        column.setEditable(false);
        let cell = NSTextFieldCell::initTextCell(NSTextFieldCell::alloc(mtm), ns_string!(""));
        cell.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        cell.setEditable(false);
        cell.setWraps(false);
        cell.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        // The cell and delegate are retained for at least as long as the table.
        unsafe {
            column.setDataCell(&cell);
            table.setTarget(Some(target));
            table.setDoubleAction(Some(objc2::sel!(openSidebarItem:)));
        }
        table.addTableColumn(&column);
        unsafe {
            table.setDataSource(Some(source));
        }
        scroll.setDocumentView(Some(&table));
        for view in [&*heading as &NSView, &folder, &up, &scroll, &hint, &choose] {
            content.addSubview(view);
        }
        Self {
            panel,
            table,
            folder,
            hint,
            up,
            heading,
            scroll,
            choose,
            cell,
        }
    }

    pub fn layout(&self, height: f64) {
        self.panel.setFrame(rect(0.0, 0.0, WIDTH, height));
        self.heading
            .setFrame(rect(16.0, height - 34.0, WIDTH - 32.0, 18.0));
        self.folder
            .setFrame(rect(16.0, height - 62.0, WIDTH - 60.0, 20.0));
        self.up
            .setFrame(rect(WIDTH - 36.0, height - 64.0, 24.0, 24.0));
        self.scroll
            .setFrame(rect(8.0, 48.0, WIDTH - 16.0, (height - 124.0).max(0.0)));
        self.hint
            .setFrame(rect(8.0, height / 2.0, WIDTH - 16.0, 20.0));
        self.choose.setFrame(rect(16.0, 10.0, WIDTH - 32.0, 28.0));
    }

    pub fn apply_theme(&self, dark: bool) {
        let background = color(if dark { 0x2e3033 } else { 0xf3f4f5 });
        let ink = color(if dark { 0xb8bfc6 } else { 0x333333 });
        let muted = color(if dark { 0x929aa2 } else { 0x777777 });
        self.panel.setFillColor(&background);
        self.scroll.setBackgroundColor(&background);
        self.table.setBackgroundColor(&background);
        self.cell.setTextColor(Some(&ink));
        self.folder.setTextColor(Some(&ink));
        self.heading.setTextColor(Some(&muted));
        self.hint.setTextColor(Some(&muted));
        self.up.setContentTintColor(Some(&ink));
        NSView::setNeedsDisplay(&self.table, true);
    }
}

pub fn icon_button(
    mtm: MainThreadMarker,
    target: &AnyObject,
    label: &str,
    symbol: &str,
    action: Sel,
) -> Retained<NSButton> {
    // Every selector passed here is implemented by the app delegate.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(label),
            Some(target),
            Some(action),
            mtm,
        )
    };
    if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&NSString::from_str(label)),
    ) {
        button.setImage(Some(&image));
        button.setImagePosition(NSCellImagePosition::ImageOnly);
    }
    button.setBordered(false);
    button.setAccessibilityLabel(Some(&NSString::from_str(label)));
    button.setToolTip(Some(&NSString::from_str(label)));
    button
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_text_files_and_folders_without_recursing_or_including_hidden_data() {
        let dir = std::env::temp_dir().join(format!("typeit-sidebar-{}", std::process::id()));
        fs::create_dir_all(dir.join("Folder")).unwrap();
        for name in [
            "Z.txt",
            "alpha.TXT",
            "Việt.md",
            "notes",
            ".hidden.txt",
            "photo.png",
            "Folder/nested.txt",
        ] {
            fs::write(dir.join(name), b"sample").unwrap();
        }
        let entries = read_folder(&dir).unwrap();
        let names: Vec<_> = entries
            .iter()
            .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["Folder", "alpha.TXT", "notes", "Việt.md", "Z.txt"]);
        assert!(entries[0].directory);
        assert!(entries[1..].iter().all(|e| !e.directory));
        assert!(read_folder(&dir.join("missing")).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
