use objc2::{MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSEvent, NSEventType, NSMenu, NSWindow, NSWindowButton, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSRect};

define_class!(
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct TypeitWindow;

    unsafe impl NSObjectProtocol for TypeitWindow {}

    impl TypeitWindow {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if !self.show_title_context_menu(event) {
                unsafe { let _: () = msg_send![super(self), sendEvent: event]; }
            }
        }
    }
);

impl TypeitWindow {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let mask = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        unsafe {
            msg_send![super(this), initWithContentRect: frame, styleMask: mask, backing: NSBackingStoreType::Buffered, defer: false]
        }
    }

    fn show_title_context_menu(&self, event: &NSEvent) -> bool {
        if event.r#type() != NSEventType::RightMouseDown || self.representedURL().is_none() {
            return false;
        }
        let Some(icon) = self.standardWindowButton(NSWindowButton::DocumentIconButton) else {
            return false;
        };
        let Some(actions) = self.standardWindowButton(NSWindowButton::DocumentVersionsButton)
        else {
            return false;
        };
        // The filename lies between these public native controls; their frames follow resizing.
        let icon = icon.convertRect_toView(icon.bounds(), None);
        let actions = actions.convertRect_toView(actions.bounds(), None);
        let point = event.locationInWindow();
        if point.x < icon.origin.x.min(actions.origin.x)
            || point.x
                > (icon.origin.x + icon.size.width).max(actions.origin.x + actions.size.width)
            || point.y < icon.origin.y.min(actions.origin.y)
            || point.y
                > (icon.origin.y + icon.size.height).max(actions.origin.y + actions.size.height)
        {
            return false;
        }
        let Some(delegate) = self.delegate() else {
            return false;
        };
        if !delegate.respondsToSelector(sel!(window:shouldPopUpDocumentPathMenu:)) {
            return false;
        }
        let menu = NSMenu::new(self.mtm());
        if !delegate.window_shouldPopUpDocumentPathMenu(self, &menu) {
            return false;
        }
        let Some(content) = self.contentView() else {
            return false;
        };
        // This window retains its frame view while it is handling the event.
        let view = unsafe { content.superview() }.unwrap_or(content);
        NSMenu::popUpContextMenu_withEvent_forView(&menu, event, &view);
        true
    }
}
