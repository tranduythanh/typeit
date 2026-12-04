use objc2::{MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{NSEvent, NSTextView};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSRect};

define_class!(
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct TypeitEditor;
    unsafe impl NSObjectProtocol for TypeitEditor {}
    impl TypeitEditor {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), mouseDown: event]; }
            if let Some(delegate) = self.delegate() && delegate.respondsToSelector(sel!(editorClicked:)) {
                unsafe { let _: () = msg_send![&*delegate, editorClicked: self]; }
            }
        }
    }
);
impl TypeitEditor {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}
