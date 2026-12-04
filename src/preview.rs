use crate::scroll_sync::SourceMap;
use objc2::{MainThreadOnly, rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{MainThreadMarker, NSBundle, NSRect, NSString, NSURL, ns_string};
use objc2_web_kit::{
    WKNavigationDelegate, WKScriptMessageHandler, WKUserContentController, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore,
};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};

pub struct Ui {
    pub web: Retained<WKWebView>,
    pub page: Option<PathBuf>,
    pub ready: Cell<bool>,
    pub source: RefCell<SourceMap>,
    controller: Retained<WKUserContentController>,
    last: RefCell<Option<(String, bool)>>,
}

impl Ui {
    pub fn new(
        mtm: MainThreadMarker,
        delegate: Option<&ProtocolObject<dyn WKNavigationDelegate>>,
        sync: Option<&ProtocolObject<dyn WKScriptMessageHandler>>,
    ) -> Self {
        let config = unsafe { WKWebViewConfiguration::new(mtm) };
        // Documents never enter WebKit's persistent cookies/cache store.
        unsafe {
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        }
        let controller = unsafe { config.userContentController() };
        if let Some(sync) = sync {
            unsafe {
                controller.addScriptMessageHandler_name(sync, ns_string!("typeitSync"));
            }
        }
        let web = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), NSRect::ZERO, &config)
        };
        unsafe {
            web.setNavigationDelegate(delegate);
        }
        let folder = NSBundle::mainBundle()
            .resourceURL()
            .and_then(|u| u.path())
            .map(|p| PathBuf::from(p.to_string()).join("preview"))
            .filter(|p| p.join("index.html").is_file())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default().join("preview"));
        let page = folder.join("index.html");
        Self {
            web,
            page: page.is_file().then_some(page),
            ready: Cell::new(false),
            source: RefCell::new(SourceMap::default()),
            controller,
            last: RefCell::new(None),
        }
    }

    pub fn load(&self) {
        if let Some(page) = &self.page {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&page.to_string_lossy()));
            let access = NSURL::fileURLWithPath(&NSString::from_str(
                &page.parent().expect("preview folder").to_string_lossy(),
            ));
            // Read access is limited to renderer assets, not the document or home folder.
            unsafe {
                self.web.loadFileURL_allowingReadAccessToURL(&url, &access);
            }
        } else {
            unsafe {
                self.web.loadHTMLString_baseURL(&NSString::from_str("<h3>Markdown preview unavailable</h3><p>Please reinstall typeit to restore its bundled renderer.</p>"), None);
            }
        }
    }

    pub fn disconnect(&self) {
        unsafe {
            self.controller
                .removeScriptMessageHandlerForName(ns_string!("typeitSync"));
        }
    }

    pub fn sync_to(&self, line: f64, edge: i8, flash: bool) {
        if !self.ready.get() || !line.is_finite() {
            return;
        }
        let script = format!(
            "window.typeitSyncTo({line}, {edge}, {flash}, {});",
            self.source.borrow().version
        );
        unsafe {
            self.web
                .evaluateJavaScript_completionHandler(&NSString::from_str(&script), None);
        }
    }

    pub fn loaded(&self) {
        self.ready.set(self.page.is_some());
        *self.last.borrow_mut() = None;
    }

    pub fn update(&self, source: String, dark: bool) {
        self.source.borrow_mut().update(&source);
        if !self.ready.get() {
            return;
        }
        let payload = (source, dark);
        if self.last.borrow().as_ref() == Some(&payload) {
            return;
        }
        let script = format!(
            "window.typeitRender({}, {}, {});",
            serde_json::to_string(&payload.0).expect("UTF-8 serializes as JSON"),
            dark,
            self.source.borrow().version
        );
        unsafe {
            self.web
                .evaluateJavaScript_completionHandler(&NSString::from_str(&script), None);
        }
        *self.last.borrow_mut() = Some(payload);
    }
}
