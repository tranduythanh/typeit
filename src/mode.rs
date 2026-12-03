use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Text,
    Markdown,
}

impl Mode {
    pub fn for_path(path: Option<&Path>) -> Self {
        match path.and_then(Path::extension).and_then(|s| s.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown") => {
                Self::Markdown
            }
            _ => Self::Text,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Markdown => "Markdown",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "Text" => Some(Self::Text),
            "Markdown" => Some(Self::Markdown),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_follows_only_markdown_extensions_and_has_a_stable_session_name() {
        for (path, expected) in [
            ("notes.md", Mode::Markdown),
            ("Việt.MARKDOWN", Mode::Markdown),
            ("notes.md.txt", Mode::Text),
            ("notes", Mode::Text),
        ] {
            assert_eq!(Mode::for_path(Some(Path::new(path))), expected);
            assert_eq!(Mode::parse(expected.name()), Some(expected));
        }
        assert_eq!(Mode::for_path(None), Mode::Text);
        assert_eq!(Mode::parse("unknown"), None);
    }
}
