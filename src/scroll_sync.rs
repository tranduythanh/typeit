use objc2_app_kit::{NSLayoutManager, NSScrollView, NSTextView};
use objc2_foundation::{NSPoint, NSRange};

#[derive(Default)]
pub struct SourceMap {
    text: String,
    pub version: u64,
    pub starts: Vec<usize>,
    pub length: usize,
}

#[derive(Debug, PartialEq)]
pub enum PreviewEvent {
    Scroll { line: f64, edge: i8 },
    Click { start: usize, end: usize },
}

impl SourceMap {
    pub fn update(&mut self, text: &str) {
        if self.text == text && !self.starts.is_empty() {
            return;
        }
        self.text = text.into();
        self.version += 1;
        self.starts = vec![0];
        let mut chars = text.chars().peekable();
        let mut offset = 0;
        while let Some(ch) = chars.next() {
            offset += ch.len_utf16();
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
                offset += 1;
            }
            if matches!(ch, '\r' | '\n') {
                self.starts.push(offset);
            }
        }
        self.length = offset;
    }

    pub fn line_for_offset(&self, offset: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= offset.min(self.length))
            .saturating_sub(1)
    }

    pub fn range(&self, start: usize, end: usize) -> NSRange {
        let from = self.starts.get(start).copied().unwrap_or(self.length);
        let to = self.starts.get(end).copied().unwrap_or(self.length);
        NSRange::new(from, to.saturating_sub(from))
    }

    pub fn event(&self, json: &str) -> Option<PreviewEvent> {
        if json.len() > 1024 || self.starts.is_empty() {
            return None;
        }
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        if value["version"].as_u64()? != self.version {
            return None;
        }
        match value["kind"].as_str()? {
            "scroll" => {
                let line = value["line"].as_f64()?;
                let edge = value["edge"].as_i64()?;
                (line.is_finite()
                    && line >= 0.0
                    && line <= self.starts.len() as f64
                    && (-1..=1).contains(&edge))
                .then_some(PreviewEvent::Scroll {
                    line,
                    edge: edge as i8,
                })
            }
            "click" => {
                let start = usize::try_from(value["start"].as_u64()?).ok()?;
                let end = usize::try_from(value["end"].as_u64()?).ok()?;
                (start < end && end <= self.starts.len())
                    .then_some(PreviewEvent::Click { start, end })
            }
            _ => None,
        }
    }
}

pub fn anchor(height: f64) -> f64 {
    (height * 0.25).min(120.0)
}

fn line_y(editor: &NSTextView, layout: &NSLayoutManager, map: &SourceMap, line: usize) -> f64 {
    let inset = editor.textContainerInset().height;
    let offset = map.starts.get(line).copied().unwrap_or(map.length);
    if offset < map.length {
        let glyph = layout.glyphIndexForCharacterAtIndex(offset);
        return inset
            + unsafe {
                layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
            }
            .origin
            .y;
    }
    let extra = layout.extraLineFragmentRect();
    if extra.size.height > 0.0 {
        return inset
            + extra.origin.y
            + if line >= map.starts.len() {
                extra.size.height
            } else {
                0.0
            };
    }
    if map.length == 0 {
        return inset;
    }
    let glyph = layout.glyphIndexForCharacterAtIndex(map.length - 1);
    let last = unsafe {
        layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
    };
    inset + last.origin.y + last.size.height
}

fn layout(editor: &NSTextView, map: &SourceMap) -> Option<objc2::rc::Retained<NSLayoutManager>> {
    if map.starts.is_empty() || editor.string().length() != map.length {
        return None;
    }
    let layout = unsafe { editor.layoutManager() }?;
    let container = unsafe { editor.textContainer() }?;
    layout.ensureLayoutForTextContainer(&container);
    Some(layout)
}

pub fn source_anchor(
    editor: &NSTextView,
    scroll: &NSScrollView,
    map: &SourceMap,
) -> Option<(f64, i8)> {
    let layout = layout(editor, map)?;
    let bounds = scroll.contentView().bounds();
    let max = (editor.frame().size.height - bounds.size.height).max(0.0);
    let edge = if bounds.origin.y <= 0.5 {
        -1
    } else if bounds.origin.y >= max - 0.5 {
        1
    } else {
        0
    };
    let y = bounds.origin.y + anchor(bounds.size.height);
    let mut low = 0;
    let mut high = map.starts.len();
    while low + 1 < high {
        let middle = (low + high) / 2;
        if line_y(editor, &layout, map, middle) <= y {
            low = middle;
        } else {
            high = middle;
        }
    }
    let from = line_y(editor, &layout, map, low);
    let to = line_y(editor, &layout, map, low + 1);
    let fraction = if to > from {
        ((y - from) / (to - from)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some((low as f64 + fraction, edge))
}

pub fn scroll_source(
    editor: &NSTextView,
    scroll: &NSScrollView,
    map: &SourceMap,
    line: f64,
    edge: i8,
) {
    let Some(layout) = layout(editor, map) else {
        return;
    };
    let index = (line.floor() as usize).min(map.starts.len() - 1);
    let from = line_y(editor, &layout, map, index);
    let to = line_y(editor, &layout, map, index + 1);
    let bounds = scroll.contentView().bounds();
    let max = (editor.frame().size.height - bounds.size.height).max(0.0);
    let y = match edge {
        -1 => 0.0,
        1 => max,
        _ => (from + (to - from) * (line - index as f64).clamp(0.0, 1.0)
            - anchor(bounds.size.height))
        .clamp(0.0, max),
    };
    scroll
        .contentView()
        .scrollToPoint(NSPoint::new(bounds.origin.x, y));
    scroll.reflectScrolledClipView(&scroll.contentView());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_markdown_lines_to_utf16_including_crlf_and_trailing_empty_lines() {
        let mut map = SourceMap::default();
        map.update("🙂 Việt\r\nMath\rEnd\n");
        assert_eq!(map.starts, [0, 9, 14, 18]);
        assert_eq!(map.length, 18);
        assert_eq!(map.range(1, 3), NSRange::new(9, 9));
        assert_eq!(map.line_for_offset(2), 0);
        assert_eq!(map.line_for_offset(18), 3);
        map.update("🙂 Việt\r\nMath\rEnd\n");
        assert_eq!(map.version, 1);
        map.update("");
        assert_eq!(map.starts, [0]);
        assert_eq!(map.version, 2);
    }
    #[test]
    fn rejects_stale_and_out_of_bounds_bridge_messages() {
        let mut map = SourceMap::default();
        map.update("First\nSecond");
        assert_eq!(
            map.event(r#"{"kind":"click","version":1,"start":0,"end":2}"#),
            Some(PreviewEvent::Click { start: 0, end: 2 })
        );
        assert_eq!(
            map.event(r#"{"kind":"scroll","version":1,"line":1.5,"edge":0}"#),
            Some(PreviewEvent::Scroll { line: 1.5, edge: 0 })
        );
        for data in [
            r#"{"kind":"click","version":0,"start":0,"end":1}"#,
            r#"{"kind":"click","version":1,"start":1,"end":99}"#,
            r#"{"kind":"scroll","version":1,"line":-1,"edge":0}"#,
            r#"{"kind":"scroll","version":1,"line":1,"edge":99}"#,
            r#"{"kind":"click","version":1,"start":2,"end":1}"#,
            "not json",
        ] {
            assert!(map.event(data).is_none());
        }
    }
}
