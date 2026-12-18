//! Matching the app name a person said ("chrome", "vs code") against the
//! names of installed or running apps. Pure, shared by every OS.

/// Lowercase letters and digits only, words separated by single spaces.
fn words(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// How well `candidate` fits `wanted`; lower is better, `None` is no match.
fn rank(candidate: &str, wanted: &[String]) -> Option<u8> {
    let cand = words(candidate);
    if cand.is_empty() || wanted.is_empty() {
        return None;
    }
    if cand == wanted {
        return Some(0);
    }
    // Same letters, different spacing: "textedit" / "Text Edit".
    if cand.concat() == wanted.concat() {
        return Some(1);
    }
    // Whole words in order: "chrome" in "Google Chrome".
    if cand.windows(wanted.len()).any(|w| w == wanted) {
        return Some(2);
    }
    // Initials: "vs code" → "Visual Studio Code" is too loose; only accept
    // a spoken name that starts the app's name ("photo" → "Photoshop").
    let (c, w) = (cand.concat(), wanted.concat());
    (w.chars().count() >= 4 && c.starts_with(&w)).then_some(3)
}

/// The best-matching name's index. Ties go to the shorter name, so "Word"
/// beats "WordPad Helper"-style longer names.
pub fn best_match<S: AsRef<str>>(names: &[S], wanted: &str) -> Option<usize> {
    let wanted = words(wanted);
    names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| rank(n.as_ref(), &wanted).map(|r| (r, n.as_ref().chars().count(), i)))
        .min()
        .map(|(_, _, i)| i)
}

/// One entry of the Windows Start menu's app list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartApp {
    pub name: String,
    /// What `shell:AppsFolder\<id>` opens.
    pub id: String,
}

/// Parses `Get-StartApps | ConvertTo-Json` output (an array, or a single
/// object when there is one app). Entries with unusable ids are dropped.
pub fn parse_start_apps(json: &str) -> Vec<StartApp> {
    #[derive(serde::Deserialize)]
    struct Raw {
        #[serde(rename = "Name")]
        name: String,
        #[serde(rename = "AppID")]
        id: String,
    }
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Either {
        Many(Vec<Raw>),
        One(Raw),
    }
    let raw = match serde_json::from_str::<Either>(json.trim().trim_start_matches('\u{FEFF}')) {
        Ok(Either::Many(v)) => v,
        Ok(Either::One(r)) => vec![r],
        Err(_) => Vec::new(),
    };
    raw.into_iter()
        .filter(|r| !r.name.trim().is_empty() && start_app_id_ok(&r.id))
        .map(|r| StartApp {
            name: r.name,
            id: r.id,
        })
        .collect()
}

/// Ids are opened through the shell, so only plain ones are accepted.
fn start_app_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 512
        && !id
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '<' | '>' | '|' | '*' | '?'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPS: &[&str] = &[
        "Google Chrome",
        "Google Chrome Canary",
        "Microsoft Word",
        "TextEdit",
        "Visual Studio Code",
        "Notes",
        "Photoshop 2026",
        "क्रोम",
    ];

    fn pick(wanted: &str) -> Option<&'static str> {
        best_match(APPS, wanted).map(|i| APPS[i])
    }

    #[test]
    fn matches_what_people_say() {
        assert_eq!(pick("google chrome"), Some("Google Chrome"));
        assert_eq!(pick("Chrome"), Some("Google Chrome"));
        assert_eq!(pick("chrome canary"), Some("Google Chrome Canary"));
        assert_eq!(pick("word"), Some("Microsoft Word"));
        assert_eq!(pick("text edit"), Some("TextEdit"));
        assert_eq!(pick("Visual Studio Code."), Some("Visual Studio Code"));
        assert_eq!(pick("photo"), Some("Photoshop 2026"));
        assert_eq!(pick("क्रोम"), Some("क्रोम"));
    }

    #[test]
    fn does_not_guess() {
        assert_eq!(pick("spotify"), None);
        assert_eq!(pick("no"), None, "short fragments never prefix-match");
        assert_eq!(pick("ord"), None, "not a whole word");
        assert_eq!(pick(""), None);
        assert_eq!(pick("../../bin/sh"), None);
    }

    #[test]
    fn start_apps_parse() {
        let many = r#"[{"Name":"Calculator","AppID":"Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"},
            {"Name":"Notepad","AppID":"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe"},
            {"Name":"Bad","AppID":"x\"y"},{"Name":" ","AppID":"ok"}]"#;
        let apps = parse_start_apps(many);
        assert_eq!(
            apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            vec!["Calculator", "Notepad"]
        );
        assert!(apps[1].id.ends_with("\\notepad.exe"));
        let one = "\u{FEFF}{\"Name\":\"Paint\",\"AppID\":\"Microsoft.Paint_8wekyb3d8bbwe!App\"}";
        assert_eq!(parse_start_apps(one).len(), 1);
        assert!(parse_start_apps("not json").is_empty());
        assert!(parse_start_apps("").is_empty());
    }
}
