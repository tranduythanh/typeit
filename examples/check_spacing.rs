// Run on the main thread: cargo run --locked --example check_spacing
#[path = "../src/typography.rs"]
mod typography;

use objc2::MainThreadOnly;
use objc2_app_kit::{NSApplication, NSFont, NSTextInputClient, NSTextView};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRange, NSRect, NSSize, NSString, ns_string};

fn main() {
    let mtm = MainThreadMarker::new().expect("TextKit checks run on the main thread");
    let _app = NSApplication::sharedApplication(mtm);
    let editor = NSTextView::initWithFrame(
        NSTextView::alloc(mtm),
        NSRect::new(NSPoint::ZERO, NSSize::new(700.0, 600.0)),
    );
    editor.setRichText(false);
    editor.setFont(Some(
        &NSFont::fontWithName_size(ns_string!("Helvetica Neue"), 16.0)
            .expect("Helvetica Neue is installed"),
    ));
    editor.setDefaultParagraphStyle(Some(&typography::default_style()));

    for (text, positions, gaps) in [
        ("Alpha\u{2028}Beta\nGamma", [0, 6, 11], [26.0, 50.0]),
        ("Alpha\u{2028}Beta\n\nGamma", [0, 6, 12], [26.0, 50.0]),
        ("Alpha\u{2028}Beta\r\n\r\nGamma", [0, 6, 14], [26.0, 50.0]),
        ("Alpha\u{2028}Beta\n\n\nGamma", [0, 6, 13], [26.0, 74.0]),
        // Offsets after an emoji must use UTF-16 rather than UTF-8.
        ("🙂 Alpha\u{2028}Việt Nam\nGamma", [3, 9, 18], [26.0, 50.0]),
        ("Alpha\u{2028}Beta\rGamma", [0, 6, 11], [26.0, 50.0]),
        ("Alpha\u{2028}Beta\u{2029}Gamma", [0, 6, 11], [26.0, 50.0]),
    ] {
        editor.setString(&NSString::from_str(text));
        typography::apply(&editor);
        assert_eq!(
            editor.string().to_string(),
            text,
            "Formatting must preserve plain text"
        );
        // The editor retains its layout manager/container; effective-range output is unused.
        let layout = unsafe { editor.layoutManager().unwrap() };
        let container = unsafe { editor.textContainer().unwrap() };
        layout.ensureLayoutForTextContainer(&container);
        let ys = positions.map(|character| {
            let glyph = layout.glyphIndexForCharacterAtIndex(character);
            unsafe {
                layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
            }
            .origin
            .y
        });
        for (actual, expected) in [(ys[1] - ys[0], gaps[0]), (ys[2] - ys[1], gaps[1])] {
            assert!(
                (actual - expected).abs() < 0.1,
                "Expected {expected}pt, got {actual}pt for {text:?}"
            );
        }
    }
    let wrapped =
        "A paragraph with enough words to wrap naturally without inserting any line break. "
            .repeat(8);
    editor.setString(&NSString::from_str(&wrapped));
    typography::apply(&editor);
    let layout = unsafe { editor.layoutManager().unwrap() };
    let container = unsafe { editor.textContainer().unwrap() };
    layout.ensureLayoutForTextContainer(&container);
    let mut lines = Vec::new();
    for character in 0..wrapped.len() {
        let glyph = layout.glyphIndexForCharacterAtIndex(character);
        let y = unsafe {
            layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
        }
        .origin
        .y;
        if lines.last() != Some(&y) {
            lines.push(y);
        }
    }
    assert!(lines.len() > 1);
    assert!(
        lines
            .windows(2)
            .all(|pair| (pair[1] - pair[0] - 26.0).abs() < 0.1)
    );
    assert_eq!(editor.string().to_string(), wrapped);
    editor.setString(ns_string!("Vietnamese: "));
    unsafe {
        editor.setMarkedText_selectedRange_replacementRange(
            ns_string!("Việt"),
            NSRange::new(4, 0),
            NSRange::new(12, 0),
        );
    }
    assert!(editor.hasMarkedText());
    let marked = editor.markedRange();
    let composing = editor.string().to_string();
    typography::apply(&editor);
    assert!(editor.hasMarkedText());
    assert_eq!(editor.markedRange(), marked);
    assert_eq!(editor.string().to_string(), composing);
    editor.unmarkText();
    typography::apply(&editor);
    assert_eq!(editor.string().to_string(), composing);
    editor.setString(ns_string!("A\nB\n\nC"));
    editor.setFont(Some(
        &NSFont::fontWithName_size(ns_string!("Menlo"), 14.0).unwrap(),
    ));
    editor.setDefaultParagraphStyle(Some(&typography::markdown_style()));
    typography::apply_for_mode(&editor, true);
    let layout = unsafe { editor.layoutManager().unwrap() };
    let container = unsafe { editor.textContainer().unwrap() };
    layout.ensureLayoutForTextContainer(&container);
    let ys = [0, 2, 4, 5].map(|i| unsafe {
        layout
            .lineFragmentRectForGlyphAtIndex_effectiveRange(
                layout.glyphIndexForCharacterAtIndex(i),
                std::ptr::null_mut(),
            )
            .origin
            .y
    });
    for pair in ys.windows(2) {
        assert!(
            (pair[1] - pair[0] - 22.0).abs() < 0.1,
            "Markdown source uses compact 22pt lines: {ys:?}"
        );
    }
    assert_eq!(editor.string().to_string(), "A\nB\n\nC");
    println!(
        "TextKit: 26pt within paragraphs, 50pt across paragraphs, blank lines counted once; UTF-8 unchanged."
    );
}
