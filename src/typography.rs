use objc2::rc::Retained;
use objc2_app_kit::{
    NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextInputClient, NSTextView,
};
use objc2_foundation::NSRange;

fn style(height: f64, spacing: f64) -> Retained<NSMutableParagraphStyle> {
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setMinimumLineHeight(height);
    paragraph.setMaximumLineHeight(height);
    paragraph.setParagraphSpacing(spacing);
    paragraph
}

pub fn default_style() -> Retained<NSMutableParagraphStyle> {
    // Typora Night: 16px type, 26px lines and a 24px margin after a paragraph.
    style(26.0, 24.0)
}

fn paragraphs(text: &str) -> Vec<(NSRange, bool)> {
    let mut runs = Vec::new();
    let (mut start, mut end, mut blank) = (0, 0, true);
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        end += ch.len_utf16();
        if matches!(ch, '\n' | '\r' | '\u{2029}') {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
                end += 1;
            }
            runs.push((NSRange::new(start, end - start), blank));
            start = end;
            blank = true;
        } else if !ch.is_whitespace() {
            blank = false;
        }
    }
    runs.push((NSRange::new(start, end - start), blank));
    runs
}

pub fn markdown_style() -> Retained<NSMutableParagraphStyle> {
    style(22.0, 0.0)
}

pub fn apply(editor: &NSTextView) {
    apply_for_mode(editor, false);
}

pub fn apply_for_mode(editor: &NSTextView, markdown: bool) {
    // Leave an input method's uncommitted composition untouched.
    if editor.hasMarkedText() {
        return;
    }
    // AppKit otherwise adds font leading on top of the fixed CSS-style line box.
    if let Some(layout) = unsafe { editor.layoutManager() } {
        layout.setUsesFontLeading(false);
    }
    // The editor retains its text storage; only display attributes are changed here.
    let Some(storage) = (unsafe { editor.textStorage() }) else {
        return;
    };
    if markdown {
        unsafe {
            storage.addAttribute_value_range(
                NSParagraphStyleAttributeName,
                &markdown_style(),
                NSRange::new(0, storage.length()),
            );
        }
        return;
    }
    let runs = paragraphs(&editor.string().to_string());
    let normal = default_style();
    let tight = style(26.0, 0.0);
    let empty = style(24.0, 0.0);
    storage.beginEditing();
    for (index, &(range, blank)) in runs.iter().enumerate() {
        if range.length == 0 {
            continue;
        }
        let paragraph = if blank {
            &empty
        } else if runs
            .get(index + 1)
            .is_some_and(|(next, blank)| *blank && next.length > 0)
        {
            // An existing empty line supplies the paragraph gap, rather than adding it twice.
            &tight
        } else {
            &normal
        };
        // Ranges cover complete UTF-16 paragraphs; the value is a valid paragraph style.
        unsafe {
            storage.addAttribute_value_range(NSParagraphStyleAttributeName, paragraph, range);
        }
    }
    storage.endEditing();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraph_ranges_preserve_utf16_crlf_and_soft_line_breaks() {
        let text = "🙂 Việt\r\n \t\r\nNext\u{2028}line\u{2029}";
        let runs = paragraphs(text);
        assert_eq!(
            runs,
            [
                (NSRange::new(0, 9), false),
                (NSRange::new(9, 4), true),
                (NSRange::new(13, 10), false),
                (NSRange::new(23, 0), true),
            ]
        );
        assert_eq!(paragraphs(""), [(NSRange::new(0, 0), true)]);
        assert_eq!(
            paragraphs("A\nB"),
            [(NSRange::new(0, 2), false), (NSRange::new(2, 1), false)]
        );
    }
}
