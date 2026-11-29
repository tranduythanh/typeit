use std::{
    cell::{Cell, RefCell},
    os::unix::fs::MetadataExt,
    time::SystemTime,
};

type FileStamp = (u64, u64, u64, SystemTime);

fn file_stamp(url: &NSURL) -> Option<FileStamp> {
    let metadata = std::fs::metadata(url.path()?.to_string()).ok()?;
    Some((
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.modified().ok()?,
    ))
}

#[derive(Default)]
pub struct DocumentState {
    contents: RefCell<Contents>,
    stamp: RefCell<Option<FileStamp>>,
    loading: Cell<bool>,
    saved_at: RefCell<Option<String>>,
}

use crate::sync::{Change, Contents};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_app_kit::{NSDocument, NSSaveOperationType};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSCocoaErrorDomain, NSData, NSDate, NSDateFormatter, NSError,
    NSLocale, NSObjectProtocol, NSString, NSURL, ns_string,
};

define_class!(
    // AppKit owns the rename, location and Finder tags controls in the title bar.
    #[unsafe(super(NSDocument))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DocumentState]
    pub struct TextDocument;

    unsafe impl NSObjectProtocol for TextDocument {}

    impl TextDocument {
        #[unsafe(method(autosavesInPlace))]
        fn autosaves_in_place() -> bool { true }

        #[unsafe(method(preservesVersions))]
        fn preserves_versions() -> bool { false }

        #[unsafe(method(autosavesDrafts))]
        fn autosaves_drafts() -> bool { false }

        #[unsafe(method_id(writableTypes))]
        fn writable_types() -> Retained<NSArray<NSString>> {
            NSArray::from_slice(&[ns_string!("public.plain-text")])
        }

        #[unsafe(method(isNativeType:))]
        fn native_type(type_name: &NSString) -> bool {
            type_name.isEqualToString(ns_string!("public.plain-text"))
        }

        #[unsafe(method_id(dataOfType:error:))]
        fn data(&self, _: &NSString, _: *mut *mut NSError) -> Retained<NSData> {
            NSData::with_bytes(self.ivars().contents.borrow().text.as_bytes())
        }

        #[unsafe(method(readFromData:ofType:error:))]
        fn read_data(&self, data: &NSData, _: &NSString, error: *mut *mut NSError) -> bool {
            self.decode_data(data, error)
        }

        #[unsafe(method(autosaveWithImplicitCancellability:completionHandler:))]
        fn autosave(&self, implicit: bool, completion: &block2::DynBlock<dyn Fn(*mut NSError)>) {
            // Wait for our check to acknowledge external writes, including identical replacements.
            let blocked = self.fileURL().and_then(|u| u.path()).is_some_and(|path| {
                !std::fs::read_to_string(path.to_string()).ok().as_deref()
                    .is_some_and(|disk| self.baseline_matches(disk))
            });
            if blocked {
                let error = unsafe { NSError::errorWithDomain_code_userInfo(NSCocoaErrorDomain, 3072, None) };
                completion.call((&*error as *const NSError as *mut NSError,));
            } else {
                unsafe { let _: () = msg_send![super(self), autosaveWithImplicitCancellability: implicit, completionHandler: completion]; }
            }
        }

        // Reloads and conflict choices belong to the main-thread activation/timer check.
        #[unsafe(method(presentedItemDidChange))]
        fn presented_item_changed(&self) {}

        #[unsafe(method(canAsynchronouslyWriteToURL:ofType:forSaveOperation:))]
        fn can_write_asynchronously(&self, _: &NSURL, _: &NSString, _: NSSaveOperationType) -> bool {
            false
        }

        #[unsafe(method(writeSafelyToURL:ofType:forSaveOperation:error:))]
        fn write_safely(&self, url: &NSURL, kind: &NSString, operation: NSSaveOperationType, error: *mut *mut NSError) -> bool {
            self.write_guarded(url, kind, operation, error)
        }
    }
);

impl TextDocument {
    fn decode_data(&self, data: &NSData, error: *mut *mut NSError) -> bool {
        // Native background reverts must not bypass the user's conflict choice.
        if !self.ivars().loading.get() {
            if !error.is_null() {
                unsafe {
                    *error = Retained::autorelease_ptr(NSError::errorWithDomain_code_userInfo(
                        NSCocoaErrorDomain,
                        3072,
                        None,
                    ));
                }
            }
            return false;
        }
        match String::from_utf8(data.to_vec()) {
            Ok(text) => {
                let mut contents = self.ivars().contents.borrow_mut();
                contents.baseline = Some(text.clone());
                contents.text = text;
                true
            }
            Err(_) => {
                if !error.is_null() {
                    unsafe {
                        *error = Retained::autorelease_ptr(NSError::errorWithDomain_code_userInfo(
                            NSCocoaErrorDomain,
                            261,
                            None,
                        ));
                    }
                }
                false
            }
        }
    }

    pub fn reload(&self) -> Result<String, Retained<NSError>> {
        let url = self.fileURL().expect("reload requires a saved file");
        let draft = self.ivars().contents.borrow().text.clone();
        let baseline = self.ivars().contents.borrow().baseline.clone();
        self.ivars().loading.set(true);
        let result = self.revertToContentsOfURL_ofType_error(&url, ns_string!("public.plain-text"));
        self.ivars().loading.set(false);
        if let Err(error) = result {
            let mut contents = self.ivars().contents.borrow_mut();
            contents.text = draft;
            contents.baseline = baseline;
            return Err(error);
        }
        *self.ivars().stamp.borrow_mut() = file_stamp(&url);
        self.clear_save_time();
        Ok(self.ivars().contents.borrow().text.clone())
    }

    fn write_guarded(
        &self,
        url: &NSURL,
        kind: &NSString,
        operation: NSSaveOperationType,
        error: *mut *mut NSError,
    ) -> bool {
        let current = self
            .fileURL()
            .and_then(|u| u.path())
            .map(|s| std::path::PathBuf::from(s.to_string()));
        let target = url.path().map(|s| std::path::PathBuf::from(s.to_string()));
        let writes_current_file = current.as_ref().zip(target.as_ref()).is_some_and(|(a, b)| {
            a == b
                || std::fs::canonicalize(a)
                    .ok()
                    .zip(std::fs::canonicalize(b).ok())
                    .is_some_and(|(a, b)| a == b)
        });
        if writes_current_file {
            let disk = url
                .path()
                .and_then(|p| std::fs::read_to_string(p.to_string()).ok());
            if !disk
                .as_deref()
                .is_some_and(|disk| self.ivars().contents.borrow().can_write(disk))
            {
                // Cancel autosave as well as explicit Save; neither may overwrite an unresolved edit.
                if !error.is_null() {
                    unsafe {
                        let cancelled =
                            NSError::errorWithDomain_code_userInfo(NSCocoaErrorDomain, 3072, None);
                        *error = Retained::autorelease_ptr(cancelled);
                    }
                }
                return false;
            }
        }
        let written = self.ivars().contents.borrow().text.clone();
        let success: bool = unsafe {
            msg_send![super(self), writeSafelyToURL: url, ofType: kind, forSaveOperation: operation, error: error]
        };
        if success && (writes_current_file || operation == NSSaveOperationType::SaveAsOperation) {
            self.ivars().contents.borrow_mut().baseline = Some(written);
            *self.ivars().stamp.borrow_mut() = file_stamp(url);
            self.record_save_time();
        }
        success
    }

    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DocumentState::default());
        // NSDocument's initializer has no additional preconditions.
        let document: Retained<Self> = unsafe { msg_send![super(this), init] };
        document.setFileType(Some(ns_string!("public.plain-text")));
        document
    }

    pub fn set_text(&self, text: String) {
        self.ivars().contents.borrow_mut().text = text;
    }

    pub fn contents(&self) -> Contents {
        self.ivars().contents.borrow().clone()
    }

    pub fn record_save_time(&self) {
        let formatter = NSDateFormatter::new();
        let locale =
            NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), ns_string!("en_US_POSIX"));
        formatter.setLocale(Some(&locale));
        formatter.setDateFormat(Some(ns_string!("HH:mm:ss")));
        *self.ivars().saved_at.borrow_mut() =
            Some(formatter.stringFromDate(&NSDate::date()).to_string());
    }

    pub fn clear_save_time(&self) {
        *self.ivars().saved_at.borrow_mut() = None;
    }

    pub fn has_changes(&self) -> bool {
        self.ivars().contents.borrow().has_changes()
    }

    pub fn save_status(&self) -> String {
        self.ivars()
            .contents
            .borrow()
            .save_status(self.ivars().saved_at.borrow().as_deref())
    }

    pub fn set_baseline(&self, text: Option<String>) {
        self.ivars().contents.borrow_mut().baseline = text;
    }

    pub fn change(&self, disk: &str) -> Change {
        self.ivars().contents.borrow().change(disk)
    }

    pub fn baseline_matches(&self, disk: &str) -> bool {
        self.ivars().contents.borrow().baseline.as_deref() == Some(disk)
            && self.fileURL().as_deref().and_then(file_stamp).as_ref()
                == self.ivars().stamp.borrow().as_ref()
    }
}
