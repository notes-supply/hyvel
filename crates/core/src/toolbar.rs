//! The toolbar: tools shown in place of the suggestions, each an action
//! with a semantic icon token drawn by the host's icon catalog.

use serde::{Serialize, Serializer};

/// The tools in order: id (also the action), icon token and spoken name.
const TOOLS: &[(&str, &str, &str)] = &[
    ("clipboard", "clipboard", "Clipboard"),
    ("gif", "gif", "Find a GIF"),
    ("paste", "paste", "Paste"),
    ("copy", "copy", "Copy"),
    ("undo", "undo", "Undo"),
    ("redo", "redo", "Redo"),
    ("language", "globe", "Language"),
    ("text-edit", "edit", "Text editing"),
    ("private", "shield", "Private mode"),
    ("settings", "settings", "Keyboard settings"),
];

/// One toolbar button as the keyboard should show it now: machine state
/// only (the host chooses colours, sizes and the icon drawing).
#[derive(Serialize)]
struct ToolItem {
    pub id: &'static str,
    pub icon: &'static str,
    /// Short text shown with the icon (the language code), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge: Option<&'static str>,
    /// Spoken description including state.
    pub spoken: std::borrow::Cow<'static, str>,
    /// On (private mode, the text-editing layer).
    pub active: bool,
    /// Shown dimmed but still usable (undo/redo fall back to app chords).
    pub dimmed: bool,
}

/// Machine state the toolbar presentation depends on.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolState {
    pub language: &'static str,
    pub multiple_languages: bool,
    pub private: bool,
    pub gifs: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub text_edit: bool,
}

// Compare just the state on each key press. Only build the buttons when
// the host actually needs an updated toolbar.
impl Serialize for ToolState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let visible = TOOLS.iter().filter(|tool| tool.0 != "gif" || self.gifs);
        serializer.collect_seq(visible.map(|&(id, icon, name)| {
            let (badge, spoken) = match id {
                "language" => {
                    let profile = crate::typing::profiles::lookup(self.language);
                    let name = profile.map_or("automatic", |p| p.name);
                    let hint = if self.multiple_languages {
                        "Tap to switch. Hold to choose a language."
                    } else {
                        "Tap to open language settings."
                    };
                    (
                        profile.map(|p| p.badge),
                        format!("Language: {name}. {hint}").into(),
                    )
                }
                "private" if self.private => (None, "Private mode on".into()),
                _ => (None, name.into()),
            };
            ToolItem {
                id,
                icon,
                badge,
                spoken,
                active: (id == "private" && self.private) || (id == "text-edit" && self.text_edit),
                dimmed: (id == "undo" && !self.can_undo) || (id == "redo" && !self.can_redo),
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;

    #[test]
    fn every_tool_is_an_action_and_shows_its_state() {
        for (id, ..) in TOOLS {
            assert!(Action::parse(id).is_ok(), "{id} is not an action");
        }
        let st = ToolState {
            language: "sv",
            multiple_languages: true,
            private: true,
            gifs: false,
            can_undo: false,
            can_redo: true,
            text_edit: false,
        };
        let items = serde_json::to_value(&st).unwrap();
        let get = |id: &str| {
            items
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["id"] == id)
                .unwrap()
        };
        assert_eq!(get("language")["badge"], "SV");
        assert!(
            get("language")["spoken"]
                .as_str()
                .unwrap()
                .contains("Tap to switch")
        );
        let one = serde_json::to_string(&ToolState {
            multiple_languages: false,
            ..st
        })
        .unwrap();
        assert!(one.contains("Tap to open language settings."));
        assert_eq!(get("undo")["dimmed"], true);
        assert_eq!(get("redo")["dimmed"], false);
        assert_eq!(get("private")["active"], true);
        assert_eq!(get("private")["spoken"], "Private mode on");
    }

    /// Every icon token the core can emit (toolbar items and key actions),
    /// written for the host's icon-catalog test. Regenerate with
    /// `UPDATE_PROTOCOL=1 cargo test`.
    #[test]
    fn icon_tokens_golden() {
        let mut tokens: Vec<&str> = TOOLS.iter().map(|t| t.1).collect();
        for (a, ..) in crate::action::NAMED {
            let action = Action::parse(a).unwrap_or_else(|e| panic!("{a}: {e}"));
            tokens.extend(action.icon());
        }
        tokens.extend(["shift_locked", "search"]);
        tokens.sort();
        tokens.dedup();
        let text = tokens.join("\n") + "\n";
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../android/app/src/test/resources/icon-tokens.txt"
        );
        if std::env::var("UPDATE_PROTOCOL").is_ok() {
            std::fs::write(path, &text).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(path).unwrap_or_default(),
            text,
            "icon tokens changed: run UPDATE_PROTOCOL=1 cargo test"
        );
    }
}
