#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Unchanged,
    MatchesDraft,
    Reload,
    Conflict,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub text: String,
    pub baseline: Option<String>,
}

impl Contents {
    pub fn has_changes(&self) -> bool {
        self.baseline.as_deref().unwrap_or("") != self.text
    }

    pub fn save_status(&self, saved_at: Option<&str>) -> String {
        if self.has_changes() {
            "Unsaved changes".into()
        } else if self.baseline.is_none() {
            "Not saved".into()
        } else if let Some(time) = saved_at {
            format!("Saved at {time}")
        } else {
            "Loaded from disk".into()
        }
    }

    pub fn change(&self, disk: &str) -> Change {
        if disk == self.text {
            Change::MatchesDraft
        } else if self.baseline.as_deref() == Some(disk) {
            Change::Unchanged
        } else if self.baseline.as_deref() == Some(self.text.as_str()) {
            Change::Reload
        } else {
            Change::Conflict
        }
    }

    pub fn can_write(&self, disk: &str) -> bool {
        matches!(self.change(disk), Change::Unchanged | Change::MatchesDraft)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(text: &str) -> Contents {
        Contents {
            text: text.into(),
            baseline: Some(text.into()),
        }
    }

    #[test]
    fn save_feedback_tracks_edits_and_never_claims_an_untitled_draft_is_saved() {
        let mut contents = Contents::default();
        assert_eq!(contents.save_status(None), "Not saved");
        assert_eq!(contents.save_status(Some("09:15:00")), "Not saved");
        contents.text = "draft".into();
        assert_eq!(contents.save_status(None), "Unsaved changes");
        contents = loaded("saved");
        assert_eq!(contents.save_status(None), "Loaded from disk");
        assert_eq!(contents.save_status(Some("09:15:00")), "Saved at 09:15:00");
        contents.text.push('!');
        assert_eq!(contents.save_status(Some("09:15:00")), "Unsaved changes");
        contents.text.pop();
        assert_eq!(contents.save_status(Some("09:15:00")), "Saved at 09:15:00");
        contents.text.clear();
        assert!(contents.has_changes());
    }

    #[test]
    fn external_edits_reload_only_without_local_edits() {
        let mut contents = loaded("original");
        assert_eq!(contents.change("external"), Change::Reload);
        assert!(!contents.can_write("external"));
        contents.text = "draft".into();
        assert_eq!(contents.change("external"), Change::Conflict);
        assert!(!contents.can_write("external"));
        assert!(contents.can_write("original"));
        // Undoing all local edits makes a reload safe again.
        contents.text = "original".into();
        assert_eq!(contents.change(""), Change::Reload);
    }

    #[test]
    fn resolving_a_conflict_does_not_authorize_later_external_edits() {
        let mut contents = loaded("original");
        contents.text = "draft".into();
        contents.baseline = Some("external".into());
        assert!(contents.can_write("external"));
        assert!(!contents.can_write("newer external"));
        contents.baseline = Some(contents.text.clone());
        assert_eq!(contents.change("draft"), Change::MatchesDraft);
    }

    #[test]
    fn identical_saves_and_whitespace_changes_are_handled_exactly() {
        let mut contents = loaded("Việt Nam\n");
        assert_eq!(contents.change("Việt Nam\n"), Change::MatchesDraft);
        assert_eq!(contents.change("Việt Nam"), Change::Reload);
        contents.text = "local".into();
        assert_eq!(contents.change("local"), Change::MatchesDraft);
        assert!(contents.can_write("local"));
    }
}
