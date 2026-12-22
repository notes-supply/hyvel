//! Logical key actions resolved from configuration strings.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Shift,
    Ctrl,
    Alt,
}

impl Modifier {
    pub const ALL: [Modifier; 3] = [Modifier::Shift, Modifier::Ctrl, Modifier::Alt];

    pub fn index(self) -> usize {
        self as usize
    }

    /// Bit used in [`crate::effect::Effect::Key`] `meta`; the Java adapter maps
    /// these to `KeyEvent.META_*` flags.
    pub fn bit(self) -> u32 {
        1 << self.index()
    }
}

/// Keys sent to the editor as key events. Named rather than numbered so the
/// Android keycode table stays in the Java adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedKey {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Tab,
    Escape,
    Enter,
    Del,
    ForwardDel,
    /// A printable ASCII letter or digit sent as a key chord (e.g. Ctrl+C).
    Char(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextAction {
    SelectAll,
    Cut,
    Copy,
    Paste,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Text(String),
    Modifier(Modifier),
    Space,
    Backspace,
    Delete,
    Enter,
    Key(NamedKey),
    /// Word movement; sent as Ctrl+arrow, which Android text views and
    /// terminals both understand.
    WordLeft,
    WordRight,
    SelectWord,
    Context(ContextAction),
    Undo,
    Redo,
    Layer(String),
    Settings,
    SwitchIme,
    /// Panels and toolbar actions; also usable as keys.
    Emoji,
    Gif,
    Clipboard,
    Voice,
    /// Cycle the selected keyboards and Automatic when available.
    Language,
    KanaToggle,
    /// Toggle manual private mode for this session.
    Private,
    /// Stop a live recording (the recording strip's stop chip); never starts one.
    VoiceStop,
    /// Toggle the text-editing layer (`nav`): the toolbar's non-gesture
    /// route to navigation keys.
    TextEdit,
    /// A hold gesture only (`hold = "cursor"`, the space bar): dragging
    /// sideways moves the cursor one character per step, either way; a
    /// release without dragging is the key's tap. Its accessibility action
    /// is the text-editing layer.
    Cursor,
}

/// Every named action (not text or `layer:`): its configuration name, the
/// action, its label, what accessibility services say for it and its icon
/// token (the host's icon catalog; text keys never get one, even when their
/// text looks like an icon: a remapped key may type any glyph).
#[rustfmt::skip]
pub const NAMED: &[(&str, Action, &str, &str, Option<&str>)] = &[
    ("backspace", Action::Backspace, "⌫", "Backspace", Some("backspace")),
    ("delete", Action::Delete, "del", "Forward delete", None),
    ("enter", Action::Enter, "⏎", "Enter", Some("enter")),
    ("space", Action::Space, "space", "Space", None),
    ("tab", Action::Key(NamedKey::Tab), "tab", "Tab", None),
    ("esc", Action::Key(NamedKey::Escape), "esc", "Escape", None),
    ("left", Action::Key(NamedKey::Left), "←", "Left arrow", Some("arrow_left")),
    ("right", Action::Key(NamedKey::Right), "→", "Right arrow", Some("arrow_right")),
    ("up", Action::Key(NamedKey::Up), "↑", "Up arrow", Some("arrow_up")),
    ("down", Action::Key(NamedKey::Down), "↓", "Down arrow", Some("arrow_down")),
    ("home", Action::Key(NamedKey::Home), "home", "Home", None),
    ("end", Action::Key(NamedKey::End), "end", "End", None),
    ("page-up", Action::Key(NamedKey::PageUp), "pgup", "Page up", None),
    ("page-down", Action::Key(NamedKey::PageDown), "pgdn", "Page down", None),
    ("word-left", Action::WordLeft, "⇤w", "Previous word", None),
    ("word-right", Action::WordRight, "w⇥", "Next word", None),
    ("select-word", Action::SelectWord, "sel w", "Select word", None),
    ("select-all", Action::Context(ContextAction::SelectAll), "all", "Select all", Some("select_all")),
    ("cut", Action::Context(ContextAction::Cut), "cut", "Cut", Some("cut")),
    ("copy", Action::Context(ContextAction::Copy), "copy", "Copy", Some("copy")),
    ("paste", Action::Context(ContextAction::Paste), "paste", "Paste", Some("paste")),
    ("undo", Action::Undo, "undo", "Undo", Some("undo")),
    ("redo", Action::Redo, "redo", "Redo", Some("redo")),
    ("shift", Action::Modifier(Modifier::Shift), "⇧", "Shift", Some("shift")),
    ("ctrl", Action::Modifier(Modifier::Ctrl), "ctrl", "Control", None),
    ("alt", Action::Modifier(Modifier::Alt), "alt", "Alt", None),
    ("emoji", Action::Emoji, "☺", "Emoji", Some("emoji")),
    ("gif", Action::Gif, "GIF", "Find a GIF", Some("gif")),
    ("clipboard", Action::Clipboard, "📋", "Clipboard", Some("clipboard")),
    ("voice", Action::Voice, "🎤", "Voice input", Some("mic")),
    ("language", Action::Language, "lang", "Change language", Some("globe")),
    ("kana-toggle", Action::KanaToggle, "かな", "Japanese kana", None),
    ("text-edit", Action::TextEdit, "edit", "Text editing", Some("edit")),
    ("cursor", Action::Cursor, "↔", "Move the cursor", None),
    ("private", Action::Private, "priv", "Private mode", Some("shield")),
    ("settings", Action::Settings, "⚙", "Keyboard settings", Some("settings")),
    ("switch-ime", Action::SwitchIme, "🌐", "Switch keyboard", Some("keyboard")),
    ("voice-stop", Action::VoiceStop, "■", "Stop recording", Some("stop")),
];

type Named = (
    &'static str,
    Action,
    &'static str,
    &'static str,
    Option<&'static str>,
);

impl Action {
    fn named(&self) -> Option<&'static Named> {
        NAMED.iter().find(|n| n.1 == *self)
    }

    pub fn parse(s: &str) -> Result<Action, String> {
        if let Some(n) = NAMED.iter().find(|n| n.0 == s) {
            return Ok(n.1.clone());
        }
        if let Some(layer) = s.strip_prefix("layer:") {
            if layer.is_empty() {
                return Err("empty layer name".into());
            }
            return Ok(Action::Layer(layer.to_string()));
        }
        let text = s.strip_prefix("text:").unwrap_or(s);
        let n = text.chars().count();
        if n == 0 || n > 16 || text.chars().any(char::is_control) {
            return Err(format!(
                "{s:?} is not a known action or 1..=16 printable characters"
            ));
        }
        if n > 1 && s == text && text.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
            // Likely a misspelled action name; require an explicit text: prefix.
            return Err(format!(
                "unknown action {s:?} (use \"text:{s}\" for literal text)"
            ));
        }
        Ok(Action::Text(text.to_string()))
    }

    /// Keys that fire on press and repeat while held.
    pub fn repeats(&self) -> bool {
        matches!(
            self,
            Action::Backspace
                | Action::Delete
                | Action::WordLeft
                | Action::WordRight
                | Action::Key(NamedKey::Left | NamedKey::Right | NamedKey::Up | NamedKey::Down)
        )
    }

    pub fn label(&self) -> String {
        match self {
            Action::Text(t) | Action::Layer(t) => t.clone(),
            a => a.named().map_or("", |n| n.2).into(),
        }
    }

    /// Semantic icon token for keys drawn with an icon instead of text.
    pub fn icon(&self) -> Option<&'static str> {
        self.named()?.4
    }

    /// The action's configuration spelling (`text:a`, `backspace`,
    /// `layer:sym`), which [`Action::parse`] reads back.
    pub fn token(&self) -> String {
        match self {
            Action::Text(t) => format!("text:{t}"),
            Action::Layer(l) => format!("layer:{l}"),
            a => a.named().map_or("unknown", |n| n.0).into(),
        }
    }

    /// Spoken description for accessibility services.
    pub fn spoken(&self) -> String {
        match self {
            Action::Text(t) => t.clone(),
            Action::Layer(l) => match l.as_str() {
                "base" => "Letters".into(),
                "sym" => "Symbols and numbers".into(),
                "nav" => "Text editing".into(),
                "sym2" => "More symbols".into(),
                other => format!("Layer {other}"),
            },
            a => a.named().map_or("", |n| n.3).into(),
        }
    }
}
