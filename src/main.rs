use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSArray, NSCopying, NSIndexSet, NSNotification, NSNotificationCenter,
    NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString, NSTimer, NSURL,
    NSUserDefaults, ns_string,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    path::PathBuf,
};

mod document;
mod editor;
mod mode;
mod paths;
mod preview;
mod quick_open;
mod scroll_sync;
mod sidebar;
mod storage;
mod sync;
mod typography;
mod window;
use document::TextDocument;
use mode::Mode;
use objc2_web_kit::{
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationType, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKWebView,
};
use sync::Change;

// A word is a whitespace-separated token containing at least one letter or number.
// This matches the usual space-based count for English and Vietnamese writing.
fn word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count()
}

fn selection_word_count(text: &NSString, range: NSRange) -> Option<usize> {
    if range.length == 0
        || range.location > text.length()
        || range.length > text.length() - range.location
    {
        return None;
    }
    // AppKit ranges use UTF-16 offsets, including when the text contains emoji.
    Some(word_count(&text.substringWithRange(range).to_string()))
}

struct Ui {
    window: Retained<NSWindow>,
    editor: Retained<NSTextView>,
    scroll: Retained<NSScrollView>,
    counter: Retained<NSTextField>,
    saved_status: Retained<NSTextField>,
    document: Retained<TextDocument>,
    controller: Retained<NSWindowController>,
    sidebar: sidebar::Ui,
    menu_button: Retained<NSButton>,
    sidebar_button: Retained<NSButton>,
    mode_button: Retained<NSPopUpButton>,
    split: Retained<NSSplitView>,
    preview: preview::Ui,
}

#[derive(Default)]
struct State {
    ui: OnceCell<Ui>,
    recovery_failed: Cell<bool>,
    checking_file: Cell<bool>,
    activation_pending: Cell<bool>,
    deferred_disk: RefCell<Option<String>>,
    read_error: RefCell<Option<String>>,
    timer: OnceCell<Retained<NSTimer>>,
    dark_mode: Cell<bool>,
    recovered: RefCell<Option<storage::Session>>,
    recovery_blocked: Cell<bool>,
    sidebar_visible: Cell<bool>,
    sidebar_folder: RefCell<Option<PathBuf>>,
    sidebar_entries: RefCell<Vec<sidebar::Entry>>,
    mode: Cell<Mode>,
    mode_path: RefCell<Option<PathBuf>>,
    styled_mode: Cell<Option<Mode>>,
    preview_timer: RefCell<Option<Retained<NSTimer>>>,
    pending_open: RefCell<Vec<PathBuf>>,
    syncing_editor: Cell<bool>,
    preview_leads: Cell<bool>,
    last_editor_y: Cell<Option<f64>>,
    highlight_range: Cell<Option<NSRange>>,
    highlight_timer: RefCell<Option<Retained<NSTimer>>>,
}

define_class!(
    // AppKit objects and all their callbacks stay on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSMenuItemValidation for Delegate {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let enabled = !matches!(item.action(), Some(action) if action == sel!(showFileInFinder:) || action == sel!(pathToClipboard:) || action == sel!(relativePathToClipboard:)) || self.current_file().is_some();
            let checked = match item.action() {
                Some(action) if action == sel!(textMode:) => Some(self.ivars().mode.get() == Mode::Text),
                Some(action) if action == sel!(markdownMode:) => Some(self.ivars().mode.get() == Mode::Markdown),
                Some(action) if action == sel!(toggleDarkMode:) => Some(self.ivars().dark_mode.get()),
                Some(action) if action == sel!(toggleSidebar:) => Some(self.ivars().sidebar_visible.get()),
                _ => None,
            };
            if let Some(checked) = checked {
                item.setState(if checked { NSControlStateValueOn } else { NSControlStateValueOff });
            }
            enabled
        }
    }

    unsafe impl NSTableViewDataSource for Delegate {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn sidebar_rows(&self, _: &NSTableView) -> isize {
            self.ivars().sidebar_entries.borrow().len() as isize
        }

        #[unsafe(method_id(tableView:objectValueForTableColumn:row:))]
        fn sidebar_value(&self, _: &NSTableView, _: Option<&NSTableColumn>, row: isize) -> Option<Retained<AnyObject>> {
            usize::try_from(row).ok().and_then(|row| self.ivars().sidebar_entries.borrow().get(row)
                .map(|e| NSString::from_str(&e.title()).into_super().into_super()))
        }
    }

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls {
                if url.isFileURL() && let Some(path) = url.path() {
                    self.ivars().pending_open.borrow_mut().push(PathBuf::from(path.to_string()));
                }
            }
            if self.ivars().ui.get().is_some() { self.open_pending_files(); }
        }

        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _: &NSNotification) {
            self.build_ui();
            self.open_pending_files();
        }

        #[unsafe(method(applicationDidBecomeActive:))]
        fn became_active(&self, _: &NSNotification) { self.schedule_activation_check(); }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _: &NSNotification) {
            if let Some(timer) = self.ivars().timer.get() { timer.invalidate(); }
            if let Some(timer) = self.ivars().preview_timer.borrow_mut().take() { timer.invalidate(); }
            self.clear_highlight();
            if let Some(ui) = self.ivars().ui.get() { ui.preview.disconnect(); }
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(self); }
        }

        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _: &NSApplication) -> NSApplicationTerminateReply {
            if self.confirm_replacement() {
                self.recover();
                NSApplicationTerminateReply::TerminateNow
            } else {
                NSApplicationTerminateReply::TerminateCancel
            }
        }
    }

    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(window:shouldPopUpDocumentPathMenu:))]
        fn document_path_menu(&self, _: &NSWindow, menu: &NSMenu) -> bool {
            self.prepare_path_menu(menu)
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_became_key(&self, _: &NSNotification) { self.schedule_activation_check(); }

        #[unsafe(method(windowDidResize:))]
        fn resized(&self, _: &NSNotification) {
            self.layout();
        }

        #[unsafe(method(windowShouldClose:))]
        fn should_close(&self, _: &NSWindow) -> bool {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
            false
        }
    }

    unsafe impl NSTextViewDelegate for Delegate {
        #[unsafe(method(textView:shouldChangeTextInRange:replacementString:))]
        fn should_edit(&self, _: &NSTextView, _: NSRange, _: Option<&NSString>) -> bool {
            self.clear_highlight();
            true
        }

        #[unsafe(method(textViewDidChangeSelection:))]
        fn selection_changed(&self, _: &NSNotification) {
            self.refresh_counter();
        }
    }
    unsafe impl NSTextDelegate for Delegate {
        #[unsafe(method(textDidChange:))]
        fn text_changed(&self, _: &NSNotification) {
            self.ivars().preview_leads.set(false);
            self.refresh();
            self.ui().document.updateChangeCount(NSDocumentChangeType::ChangeDone);
            self.recover();
        }
    }

    unsafe impl WKScriptMessageHandler for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn preview_message(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            if !unsafe { message.frameInfo().isMainFrame() } { return; }
            let body = unsafe { message.body() };
            if let Some(text) = body.downcast_ref::<NSString>() && text.length() <= 1024 {
                self.receive_preview_event(&text.to_string());
            }
        }
    }

    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:didFinishNavigation:))]
        fn preview_loaded(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            if let Some(ui) = self.ivars().ui.get() { ui.preview.loaded(); self.update_preview(); }
        }

        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn preview_navigation(&self, _: &WKWebView, action: &WKNavigationAction, decision: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
            let url = unsafe { action.request() }.URL();
            let local = url.as_ref().and_then(|u| u.path()).is_some_and(|p| self.ivars().ui.get().is_some_and(|ui| ui.preview.page.as_ref() == Some(&PathBuf::from(p.to_string()))));
            if let Some(url) = url.as_ref() {
                let scheme = url.scheme().map(|s| s.to_string());
                if unsafe { action.navigationType() } == WKNavigationType::LinkActivated && matches!(scheme.as_deref(), Some("http" | "https")) {
                    NSWorkspace::sharedWorkspace().openURL(url);
                }
            }
            decision.call((if local { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
        }
    }

    impl Delegate {
        #[unsafe(method(sourceScrolled:))]
        fn source_scrolled(&self, _: &NSNotification) {
            if self.ivars().ui.get().is_none() { return; }
            let y = self.ui().scroll.contentView().bounds().origin.y;
            if self.ivars().last_editor_y.get().is_some_and(|old| (old-y).abs()<0.5) { return; }
            self.ivars().last_editor_y.set(Some(y));
            if !self.ivars().syncing_editor.get() { self.ivars().preview_leads.set(false); self.sync_preview_to_editor(false); }
        }
        #[unsafe(method(editorClicked:))]
        fn editor_clicked(&self, _: &NSTextView) {
            if self.ivars().mode.get() != Mode::Markdown || self.ui().editor.hasMarkedText() { return; }
            self.ivars().preview_leads.set(false);
            let map = self.ui().preview.source.borrow();
            let line = map.line_for_offset(self.ui().editor.selectedRange().location);
            let range = map.range(line, line+1);
            drop(map);
            self.flash_source(range);
            self.ui().preview.sync_to(line as f64, 0, true);
        }
        #[unsafe(method(clearSourceHighlight:))]
        fn clear_source_highlight(&self, _: &NSTimer) { self.clear_highlight(); }

        #[unsafe(method(textMode:))]
        fn text_mode(&self, _: Option<&AnyObject>) { self.set_mode(Mode::Text); self.recover(); }
        #[unsafe(method(markdownMode:))]
        fn markdown_mode(&self, _: Option<&AnyObject>) { self.set_mode(Mode::Markdown); self.recover(); }
        #[unsafe(method(selectMode:))]
        fn select_mode(&self, button: &NSPopUpButton) {
            self.set_mode(if button.indexOfSelectedItem() == 1 { Mode::Markdown } else { Mode::Text });
            self.recover();
        }
        #[unsafe(method(renderPreview:))]
        fn render_preview(&self, _: &NSTimer) { self.ivars().preview_timer.borrow_mut().take(); self.update_preview(); }

        #[unsafe(method(showFileInFinder:))]
        fn show_file_in_finder(&self, _: Option<&AnyObject>) {
            if let Some(url) = self.ui().document.fileURL() {
                NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_slice(&[&*url]));
            }
        }

        #[unsafe(method(pathToClipboard:))]
        fn copy_file_path(&self, _: Option<&AnyObject>) {
            if let Some(path) = self.current_file() { self.copy_path(&path); }
        }

        #[unsafe(method(relativePathToClipboard:))]
        fn copy_relative_file_path(&self, _: Option<&AnyObject>) {
            if let Some(path) = self.current_file() {
                let base = self.ivars().sidebar_folder.borrow().clone().or_else(|| path.parent().map(|p| p.to_owned()));
                if let Some(relative) = base.as_deref().and_then(|base| paths::relative_path(&path, base)) {
                    self.copy_path(&relative);
                } else {
                    self.show_error("Couldn’t copy the relative path", "Please choose a folder in the sidebar and try again.");
                }
            }
        }

        #[unsafe(method(checkFileTimer:))]
        fn check_file_timer(&self, _: &NSTimer) {
            self.check_file(false);
            if self.ivars().sidebar_visible.get() { self.refresh_sidebar(); }
        }

        #[unsafe(method(checkFileActivated:))]
        fn check_file_activated(&self, _: &NSTimer) {
            self.ivars().activation_pending.set(false);
            if NSApplication::sharedApplication(self.mtm()).isActive() && self.ui().window.isKeyWindow() {
                self.check_file(true);
            }
        }

        #[unsafe(method(requestQuit:))]
        fn request_quit(&self, _: Option<&AnyObject>) {
            if self.check_file(true) { NSApplication::sharedApplication(self.mtm()).terminate(None); }
        }

        #[unsafe(method(renameDocument:))]
        fn rename_document(&self, sender: Option<&AnyObject>) {
            unsafe { self.ui().document.renameDocument(sender); }
        }

        #[unsafe(method(moveDocument:))]
        fn move_document(&self, sender: Option<&AnyObject>) {
            unsafe { self.ui().document.moveDocument(sender); }
        }

        #[unsafe(method(newDocument:))]
        fn new_document(&self, _: Option<&AnyObject>) {
            if self.confirm_replacement() {
                self.replace_text("", None);
            }
        }

        #[unsafe(method(openDocument:))]
        fn open_document(&self, _: Option<&AnyObject>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseDirectories(false);
            panel.setAllowsMultipleSelection(false);
            if panel.runModal() != NSModalResponseOK { return; }
            let Some(path) = panel.URL().and_then(|u| u.path()).map(|s| PathBuf::from(s.to_string())) else { return; };
            self.open_path(path);
        }

        #[unsafe(method(findInDocument:))]
        fn find_in_document(&self, sender: &NSMenuItem) {
            self.ui().window.makeFirstResponder(Some(&self.ui().editor));
            unsafe { self.ui().editor.performFindPanelAction(Some(sender)); }
        }

        #[unsafe(method(quickOpen:))]
        fn quick_open(&self, _: Option<&AnyObject>) {
            if self.ivars().sidebar_folder.borrow().is_none() && self.current_file().is_none() {
                self.choose_folder(sel!(chooseFolder:), None);
            }
            let root = self.ivars().sidebar_folder.borrow().clone()
                .or_else(|| self.current_file().and_then(|p| p.parent().map(|p| p.to_owned())));
            if let Some(root) = root {
                match quick_open::choose(self.mtm(), &root, self.ivars().dark_mode.get()) {
                    Ok(Some(path)) => { self.open_path(path); self.change_sidebar_folder(root, false); self.highlight_sidebar_file(); }
                    Ok(None) => {}
                    Err(error) => self.show_error("Couldn’t search this folder", &error.to_string()),
                }
                self.ui().window.makeKeyAndOrderFront(None);
                self.ui().window.makeFirstResponder(Some(&self.ui().editor));
            }
        }

        #[unsafe(method(saveDocument:))]
        fn save_document(&self, _: Option<&AnyObject>) { self.save(false); }

        #[unsafe(method(saveDocumentAs:))]
        fn save_document_as(&self, _: Option<&AnyObject>) { self.save(true); }

        #[unsafe(method(toggleDarkMode:))]
        fn toggle_dark_mode(&self, _: Option<&AnyObject>) {
            let dark = !self.ivars().dark_mode.get();
            self.ivars().dark_mode.set(dark);
            NSUserDefaults::standardUserDefaults().setBool_forKey(dark, ns_string!("DarkMode"));
            self.apply_theme();
        }

        #[unsafe(method(toggleSidebar:))]
        fn toggle_sidebar(&self, _: Option<&AnyObject>) {
            self.set_sidebar_visible(!self.ivars().sidebar_visible.get());
        }

        #[unsafe(method(showQuickMenu:))]
        fn show_quick_menu(&self, sender: &NSButton) {
            let menu = NSMenu::new(self.mtm());
            if let Some(main) = NSApplication::sharedApplication(self.mtm()).mainMenu() {
                for index in [1, 3] {
                    if index == 3 { menu.addItem(&NSMenuItem::separatorItem(self.mtm())); }
                    if let Some(submenu) = main.itemAtIndex(index).and_then(|item| item.submenu()) {
                        for item in submenu.itemArray() {
                            let copy = item.copy();
                            if copy.action() == Some(sel!(toggleFullScreen:)) {
                                unsafe { copy.setTarget(Some(&*self.ui().window)); }
                            }
                            menu.addItem(&copy);
                        }
                    }
                }
            }
            menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(0.0, -4.0), Some(sender));
        }

        #[unsafe(method(chooseFolder:))]
        fn choose_folder(&self, _: Option<&AnyObject>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseFiles(false);
            panel.setCanChooseDirectories(true);
            panel.setAllowsMultipleSelection(false);
            if panel.runModal() != NSModalResponseOK { return; }
            if let Some(path) = panel.URL().and_then(|u| u.path()) {
                self.change_sidebar_folder(PathBuf::from(path.to_string()), true);
                self.set_sidebar_visible(true);
            }
        }

        #[unsafe(method(parentFolder:))]
        fn parent_folder(&self, _: Option<&AnyObject>) {
            let parent = self.ivars().sidebar_folder.borrow().as_ref().and_then(|p| p.parent()).map(|p| p.to_owned());
            if let Some(parent) = parent { self.change_sidebar_folder(parent, true); }
        }

        #[unsafe(method(openSidebarItem:))]
        fn open_sidebar_item(&self, table: &NSTableView) {
            let item = usize::try_from(table.selectedRow()).ok().and_then(|row| self.ivars().sidebar_entries.borrow().get(row).cloned());
            if let Some(item) = item {
                if item.directory { self.change_sidebar_folder(item.path, true); }
                else { self.open_path(item.path); self.highlight_sidebar_file(); }
            }
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State::default());
        // NSObject's initializer has no additional preconditions.
        unsafe { msg_send![super(this), init] }
    }

    fn build_ui(&self) {
        let mtm = self.mtm();
        let app = NSApplication::sharedApplication(mtm);
        self.ivars()
            .dark_mode
            .set(NSUserDefaults::standardUserDefaults().boolForKey(ns_string!("DarkMode")));
        let defaults = NSUserDefaults::standardUserDefaults();
        self.ivars()
            .sidebar_visible
            .set(defaults.boolForKey(ns_string!("SidebarVisible")));
        *self.ivars().sidebar_folder.borrow_mut() = defaults
            .stringForKey(ns_string!("SidebarFolder"))
            .map(|s| PathBuf::from(s.to_string()));
        self.build_menu(&app);
        // Retained by State; automatic release on close is disabled below.
        let window = window::TypeitWindow::new(mtm, rect(0.0, 0.0, 1040.0, 760.0)).into_super();
        unsafe {
            window.setReleasedWhenClosed(false);
        }
        window.setTitle(ns_string!("typeit"));
        window.setTitleVisibility(NSWindowTitleVisibility::Visible);
        window.setToolbarStyle(NSWindowToolbarStyle::Expanded);
        window.setTitlebarAppearsTransparent(true);
        window.setContentMinSize(NSSize::new(600.0, 320.0));
        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        let content = window.contentView().expect("window content view");

        let scroll =
            NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, 0.0, 1040.0, 760.0));
        scroll.setBorderType(NSBorderType::NoBorder);
        scroll.setDrawsBackground(true);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(false);
        scroll.setAutohidesScrollers(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);

        let editor = editor::TypeitEditor::new(mtm, rect(0.0, 0.0, 1040.0, 760.0)).into_super();
        editor.setRichText(false);
        editor.setImportsGraphics(false);
        editor.setAllowsUndo(true);
        editor.setUsesFindBar(true);
        editor.setIncrementalSearchingEnabled(true);
        editor.setVerticallyResizable(true);
        editor.setHorizontallyResizable(false);
        editor.setMinSize(NSSize::new(0.0, 760.0));
        editor.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
        editor.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        // The text view owns its container for the lifetime of this borrow.
        if let Some(container) = unsafe { editor.textContainer() } {
            container.setWidthTracksTextView(true);
            container.setHeightTracksTextView(false);
        }
        let font = NSFont::fontWithName_size(ns_string!("Helvetica Neue"), 16.0)
            .unwrap_or_else(|| NSFont::systemFontOfSize(16.0));
        editor.setFont(Some(&font));
        editor.setUsesAdaptiveColorMappingForDarkAppearance(false);
        editor.setDefaultParagraphStyle(Some(&typography::default_style()));
        editor.setContinuousSpellCheckingEnabled(false);
        editor.setAutomaticSpellingCorrectionEnabled(false);
        editor.setAutomaticQuoteSubstitutionEnabled(false);
        editor.setAutomaticDashSubstitutionEnabled(false);
        editor.setAutomaticTextReplacementEnabled(false);
        editor.setAutomaticLinkDetectionEnabled(false);
        editor.setDelegate(Some(ProtocolObject::from_ref(self)));
        editor.setAccessibilityLabel(Some(ns_string!("typeit text editor")));
        scroll.setDocumentView(Some(&editor));
        let split = NSSplitView::initWithFrame(NSSplitView::alloc(mtm), content.bounds());
        split.setVertical(true);
        split.setDividerStyle(NSSplitViewDividerStyle::Thin);
        split.addSubview(&scroll);
        content.addSubview(&split);
        let preview = preview::Ui::new(
            mtm,
            Some(ProtocolObject::from_ref(self)),
            Some(ProtocolObject::from_ref(self)),
        );
        let sidebar = sidebar::Ui::new(mtm, self, ProtocolObject::from_ref(self));
        content.addSubview(&sidebar.panel);

        let counter = NSTextField::labelWithString(ns_string!("0 Words"), mtm);
        counter.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        counter.setFrame(rect(148.0, 3.0, 96.0, 18.0));
        counter.setAlignment(NSTextAlignment::Right);
        counter.setToolTip(Some(ns_string!(
            "Words separated by spaces; punctuation alone is ignored."
        )));
        let saved_status = NSTextField::labelWithString(ns_string!("Not saved"), mtm);
        saved_status.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        saved_status.setFrame(rect(0.0, 3.0, 144.0, 18.0));
        saved_status.setAlignment(NSTextAlignment::Right);
        saved_status.setAccessibilityLabel(Some(ns_string!("Save status")));
        saved_status.setToolTip(Some(ns_string!(
            "Last successful save or confirmation with Command-S, in local time."
        )));
        let menu_button =
            sidebar::icon_button(mtm, self, "Menu", "line.3.horizontal", sel!(showQuickMenu:));
        menu_button.setFrame(rect(354.0, 0.0, 28.0, 24.0));
        let sidebar_button = sidebar::icon_button(
            mtm,
            self,
            "Toggle Sidebar",
            "sidebar.left",
            sel!(toggleSidebar:),
        );
        sidebar_button.setFrame(rect(386.0, 0.0, 28.0, 24.0));
        let mode_button = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            rect(250.0, 0.0, 98.0, 24.0),
            false,
        );
        mode_button.addItemWithTitle(ns_string!("Text"));
        mode_button.addItemWithTitle(ns_string!("Markdown"));
        mode_button.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        mode_button.setBordered(false);
        mode_button.setAccessibilityLabel(Some(ns_string!("Document mode")));
        unsafe {
            mode_button.setTarget(Some(self));
            mode_button.setAction(Some(sel!(selectMode:)));
        }
        let status = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, 430.0, 24.0));
        status.addSubview(&mode_button);
        status.addSubview(&menu_button);
        status.addSubview(&sidebar_button);
        status.addSubview(&saved_status);
        status.addSubview(&counter);
        let accessory = NSTitlebarAccessoryViewController::new(mtm);
        accessory.setView(&status);
        accessory.setLayoutAttribute(NSLayoutAttribute::Right);
        window.addTitlebarAccessoryViewController(&accessory);

        let document = TextDocument::new(mtm);
        let controller =
            NSWindowController::initWithWindow(NSWindowController::alloc(mtm), Some(&window));
        document.addWindowController(&controller);
        NSDocumentController::sharedDocumentController(mtm).addDocument(&document);
        self.ivars()
            .ui
            .set(Ui {
                window,
                editor,
                scroll,
                counter,
                saved_status,
                document,
                controller,
                sidebar,
                menu_button,
                sidebar_button,
                mode_button,
                split,
                preview,
            })
            .ok()
            .expect("UI initialized once");
        self.ui()
            .scroll
            .contentView()
            .setPostsBoundsChangedNotifications(true);
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                self,
                sel!(sourceScrolled:),
                Some(NSViewBoundsDidChangeNotification),
                Some(&*self.ui().scroll.contentView()),
            );
        }
        self.ui().preview.load();
        self.apply_theme();
        self.layout();
        // A timer also catches editors that replace a file by renaming a temporary file.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                2.0,
                self,
                sel!(checkFileTimer:),
                None,
                true,
            )
        };
        timer.setTolerance(0.25);
        self.ivars()
            .timer
            .set(timer)
            .expect("timer initialized once");
        self.restore_session();
        if self.ivars().sidebar_folder.borrow().is_none() {
            *self.ivars().sidebar_folder.borrow_mut() = self
                .current_file()
                .and_then(|p| p.parent().map(|p| p.to_owned()));
        }
        self.refresh_sidebar();
        self.refresh();
        let ui = self.ui();
        ui.window.center();
        ui.window.makeKeyAndOrderFront(None);
        ui.window.makeFirstResponder(Some(&ui.editor));
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        self.schedule_activation_check();
    }

    fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("UI ready")
    }

    fn apply_theme(&self) {
        let ui = self.ui();
        let dark = self.ivars().dark_mode.get();
        let appearance = NSAppearance::appearanceNamed(unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        });
        NSApplication::sharedApplication(self.mtm()).setAppearance(appearance.as_deref());
        let (paper, ink, muted) = if dark {
            (0x363b40, 0xb8bfc6, 0xa5adb5)
        } else {
            (0xffffff, 0x333333, 0x949494)
        };
        let paper = color(paper);
        let ink = color(ink);
        ui.window.setBackgroundColor(Some(&paper));
        ui.scroll.setBackgroundColor(&paper);
        ui.editor.setBackgroundColor(&paper);
        ui.editor.setTextColor(Some(&ink));
        ui.editor.setInsertionPointColor(Some(&ink));
        ui.counter.setTextColor(Some(&color(muted)));
        ui.menu_button.setContentTintColor(Some(&color(muted)));
        ui.sidebar_button.setContentTintColor(Some(&color(muted)));
        ui.sidebar.apply_theme(dark);
        self.refresh_saved_status();
        self.update_preview();
    }

    fn layout(&self) {
        let Some(ui) = self.ivars().ui.get() else {
            return;
        };
        let bounds = ui
            .window
            .contentView()
            .expect("window content view")
            .bounds();
        let visible = self.ivars().sidebar_visible.get();
        let offset = if visible { sidebar::WIDTH } else { 0.0 };
        ui.sidebar.panel.setHidden(!visible);
        ui.sidebar.layout(bounds.size.height);
        ui.split.setFrame(rect(
            offset,
            0.0,
            (bounds.size.width - offset).max(0.0),
            bounds.size.height,
        ));
        ui.split.adjustSubviews();
        let width = ui.scroll.contentSize().width;
        ui.editor.setTextContainerInset(NSSize::new(
            if self.ivars().mode.get() == Mode::Markdown {
                24.0
            } else {
                ((width - 700.0) / 2.0).max(28.0)
            },
            48.0,
        ));
        ui.editor
            .setMinSize(NSSize::new(0.0, ui.scroll.contentSize().height));
    }

    fn open_pending_files(&self) {
        let paths = std::mem::take(&mut *self.ivars().pending_open.borrow_mut());
        if paths.len() > 1 {
            self.show_error("One document at a time", "typeit will open the first selected file. Use Open or Go to File to switch documents.");
        }
        if let Some(path) = paths.into_iter().next() {
            self.open_path(path);
            self.ui().window.makeKeyAndOrderFront(None);
        }
    }

    fn set_mode(&self, mode: Mode) {
        self.clear_highlight();
        self.ivars().preview_leads.set(false);
        self.ivars().mode.set(mode);
        *self.ivars().mode_path.borrow_mut() = self.current_file();
        self.ui()
            .mode_button
            .selectItemAtIndex(if mode == Mode::Markdown { 1 } else { 0 });
        let web = &self.ui().preview.web;
        if mode == Mode::Markdown {
            if unsafe { web.superview() }.is_none() {
                self.ui().split.addSubview(web);
                self.ui().split.adjustSubviews();
                self.ui()
                    .split
                    .setPosition_ofDividerAtIndex(self.ui().split.bounds().size.width / 2.0, 0);
            }
        } else {
            web.removeFromSuperview();
        }
        self.apply_editor_mode();
        self.layout();
        self.update_preview();
        self.ui().window.makeFirstResponder(Some(&self.ui().editor));
    }

    fn apply_editor_mode(&self) {
        let editor = &self.ui().editor;
        let mode = self.ivars().mode.get();
        if !editor.hasMarkedText() && self.ivars().styled_mode.get() != Some(mode) {
            let (name, size) = if mode == Mode::Markdown {
                ("Menlo", 14.0)
            } else {
                ("Helvetica Neue", 16.0)
            };
            let font = NSFont::fontWithName_size(&NSString::from_str(name), size)
                .unwrap_or_else(|| NSFont::systemFontOfSize(size));
            editor.setFont(Some(&font));
            let style = if mode == Mode::Markdown {
                typography::markdown_style()
            } else {
                typography::default_style()
            };
            editor.setDefaultParagraphStyle(Some(&style));
            self.ivars().styled_mode.set(Some(mode));
        }
        if mode == Mode::Markdown {
            typography::apply_for_mode(editor, true);
        } else {
            typography::apply(editor);
        }
    }

    fn schedule_preview(&self) {
        if let Some(timer) = self.ivars().preview_timer.borrow_mut().take() {
            timer.invalidate();
        }
        if self.ivars().mode.get() != Mode::Markdown {
            return;
        }
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                0.25,
                self,
                sel!(renderPreview:),
                None,
                false,
            )
        };
        *self.ivars().preview_timer.borrow_mut() = Some(timer);
    }

    fn update_preview(&self) {
        if self.ivars().mode.get() == Mode::Markdown {
            self.ui()
                .preview
                .update(self.text(), self.ivars().dark_mode.get());
            if !self.ivars().preview_leads.get() {
                self.sync_preview_to_editor(false);
            }
        }
    }

    fn sync_preview_to_editor(&self, flash: bool) {
        if self.ivars().mode.get() != Mode::Markdown || self.ui().editor.hasMarkedText() {
            return;
        }
        if self.ivars().syncing_editor.replace(true) {
            return;
        }
        let ui = self.ui();
        let map = ui.preview.source.borrow();
        let position = scroll_sync::source_anchor(&ui.editor, &ui.scroll, &map);
        drop(map);
        self.ivars().syncing_editor.set(false);
        if let Some((line, edge)) = position {
            ui.preview.sync_to(line, edge, flash);
        }
    }

    fn receive_preview_event(&self, json: &str) {
        if self.ivars().mode.get() != Mode::Markdown || self.ui().editor.hasMarkedText() {
            return;
        }
        let event = self.ui().preview.source.borrow().event(json);
        let Some(event) = event else {
            return;
        };
        self.ivars().preview_leads.set(true);
        self.ivars().syncing_editor.set(true);
        let map = self.ui().preview.source.borrow();
        let range = match event {
            scroll_sync::PreviewEvent::Scroll { line, edge } => {
                scroll_sync::scroll_source(&self.ui().editor, &self.ui().scroll, &map, line, edge);
                None
            }
            scroll_sync::PreviewEvent::Click { start, end } => {
                let range = map.range(start, end);
                scroll_sync::scroll_source(
                    &self.ui().editor,
                    &self.ui().scroll,
                    &map,
                    start as f64,
                    0,
                );
                self.ui()
                    .editor
                    .setSelectedRange(NSRange::new(range.location, 0));
                Some(range)
            }
        };
        drop(map);
        self.ivars()
            .last_editor_y
            .set(Some(self.ui().scroll.contentView().bounds().origin.y));
        self.ivars().syncing_editor.set(false);
        if let Some(range) = range {
            self.flash_source(range);
            self.ui().window.makeFirstResponder(Some(&self.ui().editor));
        }
    }

    fn clear_highlight(&self) {
        if let Some(timer) = self.ivars().highlight_timer.borrow_mut().take() {
            timer.invalidate();
        }
        if let Some(range) = self.ivars().highlight_range.take()
            && let Some(layout) = self
                .ivars()
                .ui
                .get()
                .and_then(|ui| unsafe { ui.editor.layoutManager() })
        {
            let length = self.ui().editor.string().length();
            let start = range.location.min(length);
            let range = NSRange::new(start, range.length.min(length - start));
            if range.length > 0 {
                layout.removeTemporaryAttribute_forCharacterRange(
                    unsafe { NSBackgroundColorAttributeName },
                    range,
                );
            }
        }
    }

    fn flash_source(&self, range: NSRange) {
        self.clear_highlight();
        if range.length == 0
            || range.location.saturating_add(range.length) > self.ui().editor.string().length()
        {
            return;
        }
        if let Some(layout) = unsafe { self.ui().editor.layoutManager() } {
            let ink = NSColor::controlAccentColor().colorWithAlphaComponent(0.22);
            unsafe {
                layout.addTemporaryAttribute_value_forCharacterRange(
                    NSBackgroundColorAttributeName,
                    &ink,
                    range,
                );
            }
            self.ivars().highlight_range.set(Some(range));
            let timer = unsafe {
                NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                    0.9,
                    self,
                    sel!(clearSourceHighlight:),
                    None,
                    false,
                )
            };
            *self.ivars().highlight_timer.borrow_mut() = Some(timer);
        }
    }

    fn prepare_path_menu(&self, menu: &NSMenu) -> bool {
        if self.current_file().is_none() {
            return false;
        }
        menu.removeAllItems();
        for (title, action) in [
            ("Show in Finder", sel!(showFileInFinder:)),
            ("Copy Relative Path", sel!(relativePathToClipboard:)),
            ("Copy Path", sel!(pathToClipboard:)),
        ] {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(self.mtm()),
                    &NSString::from_str(title),
                    Some(action),
                    ns_string!(""),
                )
            };
            unsafe {
                item.setTarget(Some(self));
            }
            menu.addItem(&item);
        }
        true
    }

    fn current_file(&self) -> Option<PathBuf> {
        self.ui()
            .document
            .fileURL()
            .and_then(|u| u.path())
            .map(|s| PathBuf::from(s.to_string()))
    }

    fn copy_path(&self, path: &std::path::Path) {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        if !pasteboard.setString_forType(&NSString::from_str(&path.to_string_lossy()), unsafe {
            NSPasteboardTypeString
        }) {
            self.show_error(
                "Couldn’t copy the path",
                "The clipboard is unavailable. Please try again.",
            );
        }
    }

    fn open_path(&self, path: PathBuf) {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                if self.confirm_replacement() {
                    self.replace_text(&text, Some(path));
                    self.ui().window.makeFirstResponder(Some(&self.ui().editor));
                }
            }
            Err(error) => self.show_error("Couldn’t open this text file", &error.to_string()),
        }
    }

    fn set_sidebar_visible(&self, visible: bool) {
        self.ivars().sidebar_visible.set(visible);
        NSUserDefaults::standardUserDefaults()
            .setBool_forKey(visible, ns_string!("SidebarVisible"));
        if visible {
            self.refresh_sidebar();
            self.highlight_sidebar_file();
        }
        self.layout();
        self.ui().window.makeFirstResponder(Some(&self.ui().editor));
    }

    fn change_sidebar_folder(&self, path: PathBuf, report_error: bool) {
        match sidebar::read_folder(&path) {
            Ok(entries) => {
                // A string is a supported UserDefaults property-list value.
                unsafe {
                    NSUserDefaults::standardUserDefaults().setObject_forKey(
                        Some(&NSString::from_str(&path.to_string_lossy())),
                        ns_string!("SidebarFolder"),
                    );
                }
                *self.ivars().sidebar_folder.borrow_mut() = Some(path);
                *self.ivars().sidebar_entries.borrow_mut() = entries;
                self.ui().sidebar.table.reloadData();
                self.refresh_sidebar();
                self.highlight_sidebar_file();
            }
            Err(error) if report_error => {
                self.show_error("Couldn’t open the folder", &error.to_string())
            }
            Err(_) => {}
        }
    }

    fn refresh_sidebar(&self) {
        let folder = self.ivars().sidebar_folder.borrow().clone();
        let ui = &self.ui().sidebar;
        let (entries, hint) = match folder.as_ref().map(|p| sidebar::read_folder(p)) {
            Some(Ok(entries)) => (entries, "No text files in this folder."),
            Some(Err(_)) => (Vec::new(), "Folder unavailable."),
            None => (Vec::new(), "Choose a folder to get started."),
        };
        let changed = *self.ivars().sidebar_entries.borrow() != entries;
        if changed {
            *self.ivars().sidebar_entries.borrow_mut() = entries;
            ui.table.reloadData();
        }
        ui.folder.setStringValue(&NSString::from_str(
            &folder
                .as_ref()
                .map(|p| {
                    p.file_name()
                        .unwrap_or(p.as_os_str())
                        .to_string_lossy()
                        .into_owned()
                })
                .unwrap_or_else(|| "No folder open".into()),
        ));
        ui.folder.setToolTip(
            folder
                .as_ref()
                .map(|p| NSString::from_str(&p.to_string_lossy()))
                .as_deref(),
        );
        ui.up
            .setEnabled(folder.as_ref().is_some_and(|p| p.parent().is_some()));
        ui.hint.setStringValue(&NSString::from_str(hint));
        ui.hint
            .setHidden(!self.ivars().sidebar_entries.borrow().is_empty());
        if changed {
            self.highlight_sidebar_file();
        }
    }

    fn highlight_sidebar_file(&self) {
        let Some(ui) = self.ivars().ui.get() else {
            return;
        };
        let path = self.current_file();
        let selected = self
            .ivars()
            .sidebar_entries
            .borrow()
            .iter()
            .position(|e| path.as_ref() == Some(&e.path));
        let row = selected.map_or(-1, |i| i as isize);
        if ui.sidebar.table.selectedRow() != row {
            let indexes = selected.map_or_else(NSIndexSet::new, NSIndexSet::indexSetWithIndex);
            ui.sidebar
                .table
                .selectRowIndexes_byExtendingSelection(&indexes, false);
        }
    }

    fn text(&self) -> String {
        self.ui().editor.string().to_string()
    }

    fn check_file(&self, force: bool) -> bool {
        if self.ivars().ui.get().is_none() || self.ivars().checking_file.get() {
            return true;
        }
        self.ivars().checking_file.set(true);
        let result = self.check_file_inner(force);
        self.ivars().checking_file.set(false);
        self.refresh_saved_status();
        self.recover();
        result
    }

    fn schedule_activation_check(&self) {
        if self.ivars().ui.get().is_none()
            || self.ivars().checking_file.get()
            || self.ivars().activation_pending.replace(true)
        {
            return;
        }
        // Finish macOS's key-window transition before presenting any conflict dialog.
        unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                0.01,
                self,
                sel!(checkFileActivated:),
                None,
                false,
            );
        }
    }

    fn check_file_inner(&self, force: bool) -> bool {
        let ui = self.ui();
        let Some(path) = ui
            .document
            .fileURL()
            .and_then(|u| u.path())
            .map(|s| PathBuf::from(s.to_string()))
        else {
            return true;
        };
        let app = NSApplication::sharedApplication(self.mtm());
        if app.modalWindow().is_some() || ui.window.attachedSheet().is_some() {
            return false;
        }
        let disk = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                let message = format!(
                    "{}\n\nYour draft is kept in typeit. Use Save As to save a separate copy.\n\n{error}",
                    path.display()
                );
                if app.isActive()
                    && (force || self.ivars().read_error.borrow().as_ref() != Some(&message))
                {
                    *self.ivars().read_error.borrow_mut() = Some(message.clone());
                    self.show_error("Couldn’t read the file on disk", &message);
                }
                return false;
            }
        };
        *self.ivars().read_error.borrow_mut() = None;
        match ui.document.change(&disk) {
            Change::Unchanged => {
                if ui.document.baseline_matches(&disk) {
                    true
                } else {
                    self.acknowledge_disk(&disk)
                }
            }
            Change::MatchesDraft => {
                if !ui.document.baseline_matches(&disk) {
                    return self.load_disk();
                }
                ui.document.set_baseline(Some(disk));
                ui.document
                    .updateChangeCount(NSDocumentChangeType::ChangeCleared);
                *self.ivars().deferred_disk.borrow_mut() = None;
                true
            }
            Change::Reload => self.load_disk(),
            Change::Conflict => {
                if !force
                    && (!app.isActive()
                        || !ui.window.isKeyWindow()
                        || self.ivars().deferred_disk.borrow().as_ref() == Some(&disk))
                {
                    return false;
                }
                let draft = self.text();
                let alert = NSAlert::new(self.mtm());
                alert.setMessageText(ns_string!("This file changed in another app"));
                alert.setInformativeText(&NSString::from_str(&format!(
                    "{}\n\nBoth versions have edits. Choose which one to keep, or decide later. Before applying your choice, typeit saves a copy of both versions in its recovery folder.", path.display()
                )));
                alert.addButtonWithTitle(ns_string!("Decide Later"));
                alert.addButtonWithTitle(ns_string!("Keep typeit Draft"));
                alert.addButtonWithTitle(ns_string!("Use Disk Version"));
                alert.setAccessoryView(Some(&self.conflict_preview(&draft, &disk)));
                let choice = alert.runModal();
                if choice != 1001 && choice != 1002 {
                    *self.ivars().deferred_disk.borrow_mut() = Some(disk);
                    return false;
                }
                // The other app can keep writing while the choice dialog is open.
                if std::fs::read_to_string(&path).ok().as_deref() != Some(&disk) {
                    return false;
                }
                if let Err(error) = storage::preserve_conflict(&path, &draft, &disk) {
                    self.show_error("Couldn’t back up both versions", &error.to_string());
                    return false;
                }
                if std::fs::read_to_string(&path).ok().as_deref() != Some(&disk) {
                    return false;
                }
                *self.ivars().deferred_disk.borrow_mut() = None;
                if choice == 1002 {
                    self.load_disk()
                } else {
                    self.acknowledge_disk(&disk)
                }
            }
        }
    }

    fn acknowledge_disk(&self, disk: &str) -> bool {
        let draft = self.text();
        match self.ui().document.reload() {
            Ok(latest) => {
                self.ui().document.set_text(draft);
                self.ui().document.set_baseline(Some(disk.to_owned()));
                self.ui()
                    .document
                    .updateChangeCount(NSDocumentChangeType::ChangeDone);
                latest == disk
            }
            Err(error) => {
                self.show_error(
                    "Couldn’t read the current disk version",
                    &error.localizedDescription().to_string(),
                );
                false
            }
        }
    }

    fn load_disk(&self) -> bool {
        self.clear_highlight();
        let ui = self.ui();
        let disk = match ui.document.reload() {
            Ok(disk) => disk,
            Err(error) => {
                self.show_error(
                    "Couldn’t reload the file",
                    &error.localizedDescription().to_string(),
                );
                return false;
            }
        };
        let selection = ui.editor.selectedRange();
        let origin = ui.scroll.contentView().bounds().origin;
        ui.editor.setString(&NSString::from_str(&disk));
        if let Some(undo) = ui.editor.undoManager() {
            undo.removeAllActions();
        }
        ui.document.set_baseline(Some(disk.to_owned()));
        ui.document
            .updateChangeCount(NSDocumentChangeType::ChangeCleared);
        let length = disk.encode_utf16().count();
        let start = selection.location.min(length);
        ui.editor.setSelectedRange(objc2_foundation::NSRange::new(
            start,
            selection.length.min(length - start),
        ));
        ui.scroll.contentView().scrollToPoint(origin);
        ui.scroll.reflectScrolledClipView(&ui.scroll.contentView());
        *self.ivars().deferred_disk.borrow_mut() = None;
        self.refresh();
        self.recover();
        true
    }

    fn conflict_preview(&self, draft: &str, disk: &str) -> Retained<NSView> {
        let mtm = self.mtm();
        let preview = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, 640.0, 220.0));
        for (x, title, text) in [(0.0, "typeit draft", draft), (328.0, "File on disk", disk)] {
            let label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
            label.setFrame(rect(x, 198.0, 312.0, 20.0));
            preview.addSubview(&label);
            let scroll =
                NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(x, 0.0, 312.0, 190.0));
            scroll.setHasVerticalScroller(true);
            scroll.setBorderType(NSBorderType::BezelBorder);
            let text_view =
                NSTextView::initWithFrame(NSTextView::alloc(mtm), rect(0.0, 0.0, 290.0, 190.0));
            text_view.setRichText(false);
            text_view.setEditable(false);
            text_view.setFont(Some(&NSFont::systemFontOfSize(13.0)));
            text_view.setTextContainerInset(NSSize::new(8.0, 8.0));
            text_view.setVerticallyResizable(true);
            text_view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            text_view.setString(&NSString::from_str(text));
            scroll.setDocumentView(Some(&text_view));
            preview.addSubview(&scroll);
        }
        preview
    }

    fn refresh(&self) {
        self.ui().preview.source.borrow_mut().update(&self.text());
        let path = self.current_file();
        if *self.ivars().mode_path.borrow() != path {
            let old = Mode::for_path(self.ivars().mode_path.borrow().as_deref());
            if old != Mode::for_path(path.as_deref()) {
                self.set_mode(Mode::for_path(path.as_deref()));
            }
            *self.ivars().mode_path.borrow_mut() = path;
        }
        self.apply_editor_mode();
        self.refresh_counter();
        self.ui().document.set_text(self.text());
        self.refresh_saved_status();
        self.ui()
            .controller
            .synchronizeWindowTitleWithDocumentName();
        self.highlight_sidebar_file();
        self.schedule_preview();
    }

    fn refresh_saved_status(&self) {
        let Some(ui) = self.ivars().ui.get() else {
            return;
        };
        let status = if self.ivars().read_error.borrow().is_some() {
            "File unavailable".into()
        } else {
            ui.document.save_status()
        };
        ui.saved_status.setStringValue(&NSString::from_str(&status));
        let ink = match (
            self.ivars().dark_mode.get(),
            status.starts_with("Saved at "),
        ) {
            (true, true) => 0x9acba6,
            (true, false) => 0xa5adb5,
            (false, true) => 0x407552,
            (false, false) => 0x7a7a7a,
        };
        ui.saved_status.setTextColor(Some(&color(ink)));
    }

    fn refresh_counter(&self) {
        let Some(ui) = self.ivars().ui.get() else {
            return;
        };
        let text = ui.editor.string();
        let selected = selection_word_count(&text, ui.editor.selectedRange());
        let count = selected.unwrap_or_else(|| word_count(&text.to_string()));
        ui.counter.setStringValue(&NSString::from_str(&format!(
            "{count} {}",
            if count == 1 { "Word" } else { "Words" }
        )));
        ui.counter.setToolTip(Some(if selected.is_some() {
            ns_string!("Counting selected text. Clear the selection to count the whole document.")
        } else {
            ns_string!("Counting the whole document. Select text to count only the selection.")
        }));
    }

    fn replace_text(&self, text: &str, path: Option<PathBuf>) {
        self.clear_highlight();
        self.ui().document.clear_save_time();
        self.ui().editor.setString(&NSString::from_str(text));
        if let Some(undo) = self.ui().editor.undoManager() {
            undo.removeAllActions();
        }
        let url = path
            .as_ref()
            .map(|p| NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy())));
        self.ui().document.setFileURL(url.as_deref());
        self.set_mode(Mode::for_path(path.as_deref()));
        self.ui()
            .document
            .set_baseline(path.as_ref().map(|_| text.to_owned()));
        *self.ivars().deferred_disk.borrow_mut() = None;
        *self.ivars().read_error.borrow_mut() = None;
        // Keep a reused blank document's name stable; objc2 omits this AppKit setter.
        if url.is_none() {
            unsafe {
                let _: () = msg_send![&*self.ui().document, setDisplayName: ns_string!("Untitled")];
            }
        }
        self.ui()
            .document
            .updateChangeCount(NSDocumentChangeType::ChangeCleared);
        self.ui()
            .editor
            .scrollRangeToVisible(objc2_foundation::NSRange::new(0, 0));
        self.refresh();
        self.recover();
        if path.is_some() {
            self.load_disk();
            if let Some(parent) = path.and_then(|p| p.parent().map(|p| p.to_owned())) {
                self.change_sidebar_folder(parent, false);
            }
        }
    }

    fn restore_session(&self) {
        let session = storage::session_path().and_then(|path| match storage::load_session(&path) {
            Ok(session) => Some(session),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                // Preserve a damaged/unreadable snapshot before any future recovery write.
                let backup = path.with_extension(format!("unreadable-{}.plist", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
                let preserved = std::fs::rename(&path, &backup).is_ok();
                self.ivars().recovery_blocked.set(!preserved);
                self.show_error("Couldn’t restore the previous session", &format!("{error}\n\nThe previous session is kept at {}. Your saved documents are unchanged.", if preserved { backup.display() } else { path.display() }));
                None
            }
        });
        let loaded = session.is_some();
        let session = session.unwrap_or_else(|| {
            let text = storage::draft_path()
                .and_then(|path| match std::fs::read_to_string(path) {
                    Ok(text) => Some(text),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                    Err(error) => {
                        self.show_error("Couldn’t restore the draft", &error.to_string());
                        None
                    }
                })
                .unwrap_or_default();
            storage::Session {
                mode: None,
                path: None,
                contents: sync::Contents {
                    text,
                    baseline: None,
                },
            }
        });
        let ui = self.ui();
        let url = session
            .path
            .as_ref()
            .map(|p| NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy())));
        ui.document.setFileURL(url.as_deref());
        self.set_mode(
            session
                .mode
                .unwrap_or_else(|| Mode::for_path(session.path.as_deref())),
        );
        ui.document.set_baseline(session.contents.baseline.clone());
        ui.editor
            .setString(&NSString::from_str(&session.contents.text));
        self.refresh();
        if session.contents.has_changes() {
            ui.document
                .updateChangeCount(NSDocumentChangeType::ChangeDone);
        }
        *self.ivars().recovered.borrow_mut() = loaded.then_some(session);
    }

    fn recover(&self) {
        if self.ivars().recovery_blocked.get() {
            return;
        }
        let session = storage::Session {
            mode: Some(self.ivars().mode.get()),
            path: self
                .ui()
                .document
                .fileURL()
                .and_then(|u| u.path())
                .map(|s| PathBuf::from(s.to_string())),
            contents: self.ui().document.contents(),
        };
        if self.ivars().recovered.borrow().as_ref() == Some(&session) {
            return;
        }
        let result = storage::session_path()
            .ok_or_else(|| std::io::Error::other("Home directory unavailable"))
            .and_then(|path| storage::save_session(&path, &session));
        if let Err(error) = result {
            if !self.ivars().recovery_failed.replace(true) {
                self.show_error(
                    "Draft recovery is unavailable. Please save your file.",
                    &error.to_string(),
                );
            }
        } else {
            self.ivars().recovery_failed.set(false);
            *self.ivars().recovered.borrow_mut() = Some(session);
        }
    }

    fn save(&self, save_as: bool) -> bool {
        if !save_as && !self.check_file(true) {
            return false;
        }
        let current = self
            .ui()
            .document
            .fileURL()
            .and_then(|url| url.path())
            .map(|s| PathBuf::from(s.to_string()));
        if !save_as && current.is_some() && !self.ui().document.has_changes() {
            self.ui().document.record_save_time();
            self.refresh_saved_status();
            return true;
        }
        let path = if let Some(path) = current.as_ref().filter(|_| !save_as) {
            path.clone()
        } else {
            let panel = NSSavePanel::savePanel(self.mtm());
            panel.setCanCreateDirectories(true);
            panel.setNameFieldStringValue(&NSString::from_str(
                &current
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| {
                        if self.ivars().mode.get() == Mode::Markdown {
                            "Untitled.md".into()
                        } else {
                            "Untitled.txt".into()
                        }
                    }),
            ));
            if panel.runModal() != NSModalResponseOK {
                return false;
            }
            let Some(path) = panel
                .URL()
                .and_then(|u| u.path())
                .map(|s| PathBuf::from(s.to_string()))
            else {
                return false;
            };
            path
        };
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // The synchronous AppKit entry point keeps Save/Cancel confirmation transactional.
        #[allow(deprecated)]
        let result = self.ui().document.saveToURL_ofType_forSaveOperation_error(
            &url,
            ns_string!("public.plain-text"),
            if save_as || current.is_none() {
                NSSaveOperationType::SaveAsOperation
            } else {
                NSSaveOperationType::SaveOperation
            },
        );
        match result {
            Ok(()) => {
                self.ui().document.setFileURL(Some(&url));
                self.ui().document.record_save_time();
                *self.ivars().read_error.borrow_mut() = None;
                self.ui()
                    .document
                    .updateChangeCount(NSDocumentChangeType::ChangeCleared);
                self.refresh();
                self.recover();
                if current.as_ref() != Some(&path)
                    && let Some(parent) = path.parent()
                {
                    self.change_sidebar_folder(parent.to_owned(), false);
                }
                true
            }
            Err(error) => {
                self.show_error("Couldn’t save the file", &error.to_string());
                false
            }
        }
    }

    fn confirm_replacement(&self) -> bool {
        if !self.check_file(true) {
            return false;
        }
        if !self.ui().document.isDocumentEdited() {
            return true;
        }
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(ns_string!("Save your changes?"));
        alert.setInformativeText(ns_string!("Save this text to a file before continuing."));
        alert.addButtonWithTitle(ns_string!("Save"));
        alert.addButtonWithTitle(ns_string!("Cancel"));
        alert.addButtonWithTitle(ns_string!("Don’t Save"));
        match alert.runModal() {
            1000 => self.save(false),
            1002 => {
                if self.ui().document.fileURL().is_some() {
                    self.load_disk()
                } else {
                    self.replace_text("", None);
                    true
                }
            }
            _ => false,
        }
    }

    fn show_error(&self, title: &str, message: &str) {
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(message));
        alert.runModal();
    }

    fn build_menu(&self, app: &NSApplication) {
        let main = NSMenu::new(self.mtm());
        for (title, entries) in [
            (
                "typeit",
                vec![("Quit typeit", sel!(requestQuit:), "q", false, true)],
            ),
            (
                "File",
                vec![
                    ("New", sel!(newDocument:), "n", false, true),
                    ("Open…", sel!(openDocument:), "o", false, true),
                    ("Go to File…", sel!(quickOpen:), "t", false, true),
                    ("Open Folder…", sel!(chooseFolder:), "o", true, true),
                    ("Save", sel!(saveDocument:), "s", false, true),
                    ("Save As…", sel!(saveDocumentAs:), "s", true, true),
                ],
            ),
            (
                "Edit",
                vec![
                    ("Undo", sel!(undo:), "z", false, false),
                    ("Redo", sel!(redo:), "z", true, false),
                    ("Cut", sel!(cut:), "x", false, false),
                    ("Copy", sel!(copy:), "c", false, false),
                    ("Paste", sel!(pasteAsPlainText:), "v", false, false),
                    ("Select All", sel!(selectAll:), "a", false, false),
                    ("Find…", sel!(findInDocument:), "f", false, true),
                    ("Find Next", sel!(findInDocument:), "g", false, true),
                    ("Find Previous", sel!(findInDocument:), "g", true, true),
                ],
            ),
            (
                "View",
                vec![
                    ("Text Mode", sel!(textMode:), "", false, true),
                    ("Markdown Mode", sel!(markdownMode:), "m", true, true),
                    ("Toggle Sidebar", sel!(toggleSidebar:), "b", true, true),
                    ("Dark Mode", sel!(toggleDarkMode:), "l", true, true),
                    (
                        "Enter Full Screen",
                        sel!(toggleFullScreen:),
                        "f",
                        true,
                        false,
                    ),
                ],
            ),
        ] {
            let root = NSMenuItem::new(self.mtm());
            root.setTitle(&NSString::from_str(title));
            let submenu =
                NSMenu::initWithTitle(NSMenu::alloc(self.mtm()), &NSString::from_str(title));
            for (label, action, key, shift, target_self) in entries {
                // Selectors are either implemented above or provided by AppKit's responder chain.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(self.mtm()),
                        &NSString::from_str(label),
                        Some(action),
                        &NSString::from_str(key),
                    )
                };
                if action == sel!(findInDocument:) {
                    item.setTag(if key == "f" {
                        1
                    } else if shift {
                        3
                    } else {
                        2
                    });
                }
                if target_self {
                    unsafe {
                        item.setTarget(Some(self));
                    }
                }
                if action == sel!(toggleDarkMode:) {
                    item.setState(if self.ivars().dark_mode.get() {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });
                }
                if shift {
                    item.setKeyEquivalentModifierMask(
                        NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
                    );
                }
                submenu.addItem(&item);
            }
            root.setSubmenu(Some(&submenu));
            main.addItem(&root);
        }
        app.setMainMenu(Some(&main));
    }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn color(rgb: u32) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from((rgb >> 16) & 255) / 255.0,
        f64::from((rgb >> 8) & 255) / 255.0,
        f64::from(rgb & 255) / 255.0,
        1.0,
    )
}

fn main() {
    let mtm = MainThreadMarker::new().expect("Run on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    let delegate = Delegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}

#[cfg(test)]
mod tests {
    use super::{selection_word_count, word_count};
    use objc2_foundation::{NSRange, NSString};

    #[test]
    fn selection_counts_use_utf16_and_empty_selection_counts_the_document() {
        let text = NSString::from_str("🙂 Xin chào Việt Nam — !!!");
        assert_eq!(word_count(&text.to_string()), 4);
        assert_eq!(selection_word_count(&text, NSRange::new(3, 8)), Some(2));
        assert_eq!(selection_word_count(&text, NSRange::new(7, 2)), Some(1));
        assert_eq!(selection_word_count(&text, NSRange::new(0, 2)), Some(0));
        assert_eq!(selection_word_count(&text, NSRange::new(3, 0)), None);
        assert_eq!(
            selection_word_count(&text, NSRange::new(usize::MAX, 1)),
            None
        );
        assert_eq!(
            selection_word_count(&text, NSRange::new(text.length(), 1)),
            None
        );
        let combining = NSString::from_str("🙂 Vie\u{302}\u{323}t Nam");
        assert_eq!(
            selection_word_count(&combining, NSRange::new(3, 6)),
            Some(1)
        );
    }
    #[test]
    fn counts_plain_text_without_interpreting_markup() {
        for (text, expected) in [
            ("", 0),
            (" \t\n", 0),
            ("Xin chào Việt Nam", 4),
            ("Hello, world!", 2),
            ("one\ttwo\nthree\u{a0}four", 4),
            ("... — !!!", 0),
            ("don't well-being 2026", 3),
            ("# Heading **plain**", 2),
            ("Tiếng Việt", 2),
        ] {
            assert_eq!(word_count(text), expected, "{text:?}");
        }
    }
}
