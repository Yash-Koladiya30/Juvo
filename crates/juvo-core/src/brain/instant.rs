//! Instant intents: common commands handled by a fixed phrase grammar, with
//! no model call (SPEC §5.5.1). English and Hindi. Results are ordinary
//! actions, so they still pass through the guard.

use crate::action::{Action, Target, WaitUntil};
use crate::mode::Mode;
use crate::platform::ScrollDirection;
pub use crate::platform::SystemCommand;
use crate::stop::is_stop_phrase;

#[derive(Debug, Clone, PartialEq)]
pub enum InstantIntent {
    Actions(Vec<Action>),
    System(SystemCommand),
    SetMode(Mode),
    /// Repeat the previous scroll ("again", "a bit more").
    Again,
    Stop,
}

const PREFIXES: &[&str] = &[
    "hey juvo",
    "ok juvo",
    "okay juvo",
    "juvo",
    "जुवो",
    "please",
    "can you",
    "could you",
    "would you",
    "kindly",
    "प्लीज़",
    "प्लीज",
];
const SUFFIXES: &[&str] = &["please", "for me", "now", "प्लीज़", "प्लीज"];

/// Words that suggest a multi-step task: leave those to the planner.
const TASK_WORDS: &[&str] = &[" and ", " then ", " after ", " before ", " और ", " फिर "];

/// Hindi letters with a nukta can arrive precomposed (U+0958–U+095F) or
/// as base + U+093C; use the decomposed form, as Unicode NFC does.
fn decompose_nukta(text: &str) -> String {
    const BASE: [char; 8] = [
        '\u{0915}', '\u{0916}', '\u{0917}', '\u{091C}', '\u{0921}', '\u{0922}', '\u{092B}',
        '\u{092F}',
    ];
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{0958}'..='\u{095F}' => {
                out.push(BASE[c as usize - 0x958]);
                out.push('\u{093C}');
            }
            c => out.push(c),
        }
    }
    out
}

fn normalize(text: &str) -> String {
    let lowered: String = decompose_nukta(text)
        .chars()
        .map(|c| {
            if c.is_alphanumeric()
                || c.is_whitespace()
                || ('\u{0900}'..='\u{097F}').contains(&c)
                || c == '+'
            {
                c
            } else {
                ' '
            }
        })
        .flat_map(char::to_lowercase)
        .collect();
    let mut t = lowered.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let before = t.clone();
        for p in PREFIXES {
            if let Some(rest) = t.strip_prefix(p) {
                if rest.is_empty() || rest.starts_with(' ') {
                    t = rest.trim().to_owned();
                }
            }
        }
        for s in SUFFIXES {
            if let Some(rest) = t.strip_suffix(s) {
                if rest.is_empty() || rest.ends_with(' ') {
                    t = rest.trim().to_owned();
                }
            }
        }
        if t == before {
            return t;
        }
    }
}

fn key(keys: &[&str]) -> Action {
    Action::Key {
        keys: keys.iter().map(|k| (*k).to_owned()).collect(),
        why: None,
    }
}

fn scroll(direction: ScrollDirection, amount: u32) -> Action {
    Action::Scroll {
        target: None,
        direction,
        amount,
        why: None,
    }
}

fn number(word: &str) -> Option<u32> {
    word.parse().ok().or(match word {
        "one" | "एक" => Some(1),
        "two" | "दो" => Some(2),
        "three" | "तीन" => Some(3),
        "four" | "चार" => Some(4),
        "five" | "पांच" | "पाँच" => Some(5),
        "ten" | "दस" => Some(10),
        _ => None,
    })
}

fn amount_in(words: &[&str], default: u32) -> u32 {
    if words
        .iter()
        .any(|w| matches!(*w, "bit" | "little" | "थोड़ा"))
    {
        return 1;
    }
    if words.iter().any(|w| matches!(*w, "lot" | "बहुत")) {
        return 10;
    }
    words
        .iter()
        .find_map(|w| number(w))
        .map_or(default, |n| n.clamp(1, 20))
}

/// Recognises an instant intent, or `None` to send the request to the planner.
pub fn recognize(text: &str) -> Option<InstantIntent> {
    if is_stop_phrase(text) {
        return Some(InstantIntent::Stop);
    }
    let t = normalize(text);
    if t.is_empty() {
        return None;
    }
    let padded = format!(" {t} ");
    let words: Vec<&str> = t.split(' ').collect();

    // "type …" and "press …" carry free text: check them before task words.
    if let Some(rest) = t
        .strip_prefix("type ")
        .or_else(|| t.strip_prefix("टाइप करो "))
    {
        let original_case = text.trim();
        let start = original_case.len().saturating_sub(rest.len());
        let typed = original_case
            .get(start..)
            .filter(|s| s.to_lowercase() == rest)
            .unwrap_or(rest);
        return Some(InstantIntent::Actions(vec![Action::Type {
            target: None,
            text: typed.to_owned(),
            why: None,
        }]));
    }
    if let Some(rest) = t.strip_prefix("press ").or_else(|| t.strip_prefix("hit ")) {
        let keys: Vec<String> = rest
            .split(['+', ' '])
            .filter(|k| !k.is_empty())
            .map(str::to_owned)
            .collect();
        let action = Action::Key { keys, why: None };
        return action
            .validate()
            .is_ok()
            .then(|| InstantIntent::Actions(vec![action]));
    }
    if TASK_WORDS.iter().any(|w| padded.contains(w)) {
        return None;
    }

    // Opening apps.
    for p in ["open ", "launch ", "start ", "switch to ", "go to "] {
        if let Some(app) = t.strip_prefix(p) {
            let app = app_name(app);
            return (!app.is_empty() && app.split(' ').count() <= 4).then(|| {
                InstantIntent::Actions(vec![Action::Open {
                    app: title_case(app),
                    why: None,
                }])
            });
        }
    }
    if let Some(app) = t.strip_suffix(" खोलो").or_else(|| t.strip_suffix(" खोलें"))
    {
        return Some(InstantIntent::Actions(vec![Action::Open {
            app: title_case(app),
            why: None,
        }]));
    }

    let has = |w: &str| words.contains(&w);
    let intent = match t.as_str() {
        "again"
        | "one more"
        | "a bit more"
        | "a little more"
        | "more"
        | "फिर से"
        | "और"
        | "थोड़ा और" => InstantIntent::Again,
        "teach me" | "teach mode" | "show me how" | "सिखाओ" => {
            InstantIntent::SetMode(Mode::Teach)
        }
        "preview mode" | "preview" => InstantIntent::SetMode(Mode::Preview),
        "assist mode" | "assist" => InstantIntent::SetMode(Mode::Assist),
        "autopilot" | "autopilot mode" => InstantIntent::SetMode(Mode::Autopilot),
        "page down" | "next page" => InstantIntent::Actions(vec![key(&["pagedown"])]),
        "page up" | "previous page" => InstantIntent::Actions(vec![key(&["pageup"])]),
        "new tab" | "नया टैब" => InstantIntent::Actions(vec![key(&["ctrl", "t"])]),
        "new window" => InstantIntent::Actions(vec![key(&["ctrl", "n"])]),
        "close tab" | "टैब बंद करो" => {
            InstantIntent::Actions(vec![key(&["ctrl", "w"])])
        }
        "next tab" => InstantIntent::Actions(vec![key(&["ctrl", "tab"])]),
        "previous tab" | "last tab" => InstantIntent::Actions(vec![key(&["ctrl", "shift", "tab"])]),
        "copy" | "copy that" | "कॉपी करो" => {
            InstantIntent::Actions(vec![key(&["ctrl", "c"])])
        }
        "paste" | "paste it" | "पेस्ट करो" => {
            InstantIntent::Actions(vec![key(&["ctrl", "v"])])
        }
        "cut" => InstantIntent::Actions(vec![key(&["ctrl", "x"])]),
        "undo" | "undo that" => InstantIntent::Actions(vec![key(&["ctrl", "z"])]),
        "redo" => InstantIntent::Actions(vec![key(&["ctrl", "shift", "z"])]),
        "select all" => InstantIntent::Actions(vec![key(&["ctrl", "a"])]),
        "save" | "save it" | "सेव करो" => {
            InstantIntent::Actions(vec![key(&["ctrl", "s"])])
        }
        "find" | "search" => InstantIntent::Actions(vec![key(&["ctrl", "f"])]),
        "go back" | "back" => InstantIntent::Actions(vec![key(&["alt", "left"])]),
        "go forward" | "forward" => InstantIntent::Actions(vec![key(&["alt", "right"])]),
        "reload" | "refresh" => InstantIntent::Actions(vec![key(&["ctrl", "r"])]),
        "zoom in" => InstantIntent::Actions(vec![key(&["ctrl", "="])]),
        "zoom out" => InstantIntent::Actions(vec![key(&["ctrl", "-"])]),
        "wait" | "wait a second" => InstantIntent::Actions(vec![Action::Wait {
            until: WaitUntil::Delay { ms: 1000 },
            timeout_ms: 2000,
            why: None,
        }]),
        "mute" | "म्यूट करो" | "आवाज़ बंद करो" => {
            InstantIntent::System(SystemCommand::Mute)
        }
        "unmute" => InstantIntent::System(SystemCommand::Unmute),
        "volume up" | "louder" | "आवाज़ बढ़ाओ" | "आवाज बढ़ाओ" => {
            InstantIntent::System(SystemCommand::VolumeUp)
        }
        "volume down" | "quieter" | "softer" | "आवाज़ कम करो" | "आवाज कम करो" => {
            InstantIntent::System(SystemCommand::VolumeDown)
        }
        "brightness up" | "brighter" => InstantIntent::System(SystemCommand::BrightnessUp),
        "brightness down" | "dimmer" => InstantIntent::System(SystemCommand::BrightnessDown),
        "play" | "pause" | "play pause" | "resume music" | "चलाओ" | "रोको गाना" => {
            InstantIntent::System(SystemCommand::PlayPause)
        }
        "next song" | "next track" | "skip" | "अगला गाना" => {
            InstantIntent::System(SystemCommand::NextTrack)
        }
        "previous song" | "previous track" | "पिछला गाना" => {
            InstantIntent::System(SystemCommand::PreviousTrack)
        }
        "lock screen" | "lock my computer" | "lock" | "स्क्रीन लॉक करो" => {
            InstantIntent::System(SystemCommand::LockScreen)
        }
        "screenshot" | "take a screenshot" | "स्क्रीनशॉट लो" => {
            InstantIntent::System(SystemCommand::Screenshot)
        }
        _ => {
            if let Some(app) = app_to_quit(&t) {
                return Some(InstantIntent::Actions(vec![Action::Quit {
                    app: title_case(app),
                    why: None,
                }]));
            }
            if (has("volume") || has("आवाज़")) && (has("to") || has("at")) {
                let n = words.iter().find_map(|w| w.parse::<u8>().ok())?;
                return Some(InstantIntent::System(SystemCommand::VolumeSet(n.min(100))));
            }
            let dir = if has("down") || has("नीचे") {
                Some(ScrollDirection::Down)
            } else if has("up") || has("ऊपर") {
                Some(ScrollDirection::Up)
            } else if has("left") {
                Some(ScrollDirection::Left)
            } else if has("right") {
                Some(ScrollDirection::Right)
            } else {
                None
            };
            let is_scroll = has("scroll") || has("स्क्रॉल");
            return match dir {
                Some(d) if is_scroll && words.len() <= 6 => {
                    Some(InstantIntent::Actions(vec![scroll(
                        d,
                        amount_in(&words, 3),
                    )]))
                }
                _ => None,
            };
        }
    };
    Some(intent)
}

/// Words after "close" that name something on screen, not an app. Left to
/// the planner, and never matched loosely against app names ("close window"
/// must not quit an app called "Windows App").
const NOT_APPS: &[&str] = &[
    "window",
    "windows",
    "this window",
    "tab",
    "tabs",
    "all tabs",
    "this tab",
    "this",
    "it",
    "that",
    "all",
    "everything",
    "dialog",
    "popup",
    "menu",
    "sidebar",
    "panel",
    "file",
    "document",
    "folder",
    "full screen",
    "fullscreen",
    "this app",
    "app",
    "application",
];

/// The app in "quit Chrome", "close the calculator", "exit Notes" or
/// "Chrome बंद करो".
fn app_to_quit(t: &str) -> Option<&str> {
    let said = ["quit ", "close ", "exit "]
        .iter()
        .find_map(|p| t.strip_prefix(p))
        .or_else(|| {
            ["बंद करो", "बंद कर दो", "बंद करें"]
                .iter()
                .find_map(|s| t.strip_suffix(s))
        })?;
    let app = app_name(said);
    let ok = !app.is_empty() && app.split(' ').count() <= 4 && !NOT_APPS.contains(&app);
    ok.then_some(app)
}

/// The app's own name in "open the calculator app": people say "the", "my"
/// or "app", which no app is called by.
fn app_name(said: &str) -> &str {
    let mut name = said.trim();
    for article in ["the ", "my ", "a ", "an "] {
        if let Some(rest) = name.strip_prefix(article) {
            name = rest.trim_start();
            break;
        }
    }
    for word in [" application", " app"] {
        if let Some(rest) = name.strip_suffix(word) {
            name = rest.trim_end();
            break;
        }
    }
    name
}

fn title_case(app: &str) -> String {
    app.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The previous scroll, for "again" / "a bit more".
pub fn repeat_of(last: Option<&Action>) -> Option<Action> {
    match last? {
        a @ Action::Scroll { .. } => Some(a.clone()),
        Action::Key { keys, .. } if keys.iter().any(|k| k == "pagedown" || k == "pageup") => {
            last.cloned()
        }
        _ => None,
    }
}

/// Whether the action needs a target that instant intents never provide.
pub fn is_untargeted(a: &Action) -> bool {
    !matches!(a.target(), Some(Target::Element { .. }))
}

#[cfg(test)]
mod tests;
