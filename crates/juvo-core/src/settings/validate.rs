//! Validation and repair of loaded settings.

use std::ops::RangeInclusive;

use super::hotkey::Hotkey;
use super::model::{CloudProviderKind, Settings, SYSTEM_SPEECH};
use crate::mode::Mode;
use crate::providers::BaseUrl;

pub const UI_LOCALES: [&str; 5] = ["en-US", "en-GB", "en-CA", "en-IN", "hi-IN"];

/// One invalid setting, named by its dotted path (e.g. `safety.max_steps`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Issue {
    pub field: String,
    pub problem: String,
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.problem)
    }
}

fn range(issues: &mut Vec<Issue>, field: &str, v: u32, r: RangeInclusive<u32>) {
    if !r.contains(&v) {
        issues.push(Issue {
            field: field.into(),
            problem: format!("must be between {} and {}", r.start(), r.end()),
        });
    }
}

fn issue(issues: &mut Vec<Issue>, field: &str, problem: impl Into<String>) {
    issues.push(Issue {
        field: field.into(),
        problem: problem.into(),
    });
}

impl Settings {
    /// Every problem with these settings. Empty means valid.
    pub fn validate(&self) -> Vec<Issue> {
        let mut out = Vec::new();
        let g = &self.general;
        if let Err(e) = Hotkey::parse(&g.hotkey) {
            issue(&mut out, "general.hotkey", e.to_string());
        }
        if !(0.0..=1.0).contains(&g.wake_sensitivity) {
            issue(
                &mut out,
                "general.wake_sensitivity",
                "must be between 0 and 1",
            );
        }
        if g.speech_languages.is_empty() {
            issue(
                &mut out,
                "general.speech_languages",
                "needs at least one language",
            );
        }
        if !UI_LOCALES.contains(&g.ui_locale.as_str()) {
            issue(&mut out, "general.ui_locale", "unsupported locale");
        }
        if self.modes.default_mode == Mode::Autopilot && !self.modes.autopilot_allowed {
            issue(&mut out, "modes.default_mode", "Autopilot is not allowed");
        }
        let s = &self.safety;
        range(
            &mut out,
            "safety.confirm_countdown_secs",
            s.confirm_countdown_secs,
            5..=30,
        );
        range(&mut out, "safety.max_steps", s.max_steps, 1..=200);
        range(&mut out, "safety.max_replans", s.max_replans, 0..=20);
        range(
            &mut out,
            "safety.task_timeout_secs",
            s.task_timeout_secs,
            10..=3600,
        );
        range(
            &mut out,
            "safety.stop_double_esc_ms",
            s.stop_double_esc_ms,
            200..=1500,
        );
        range(
            &mut out,
            "privacy.audit_retention_days",
            self.privacy.audit_retention_days,
            1..=365,
        );
        range(
            &mut out,
            "models.idle_unload_secs",
            self.models.idle_unload_secs,
            30..=86_400,
        );
        for (i, p) in self.cloud.providers.iter().enumerate() {
            let field = format!("cloud.providers[{i}].base_url");
            match &p.base_url {
                Some(_) if p.kind == CloudProviderKind::ChatGpt => {
                    issue(&mut out, &field, "cannot be changed for ChatGPT")
                }
                Some(_) if p.kind == CloudProviderKind::Codex => {
                    issue(&mut out, &field, "Codex has no address")
                }
                Some(u) => {
                    if let Err(e) = BaseUrl::parse(u) {
                        issue(&mut out, &field, e);
                    }
                }
                None if p.kind == CloudProviderKind::OpenAiCompatible => {
                    issue(&mut out, &field, "required for OpenAI-compatible providers")
                }
                None => {}
            }
        }
        if let Some(id) = &self.models.planner {
            if !self.cloud.providers.iter().any(|p| p.id() == *id) {
                issue(&mut out, "models.planner", "no such provider");
            }
        }
        if let Some(id) = &self.models.speech {
            if id != SYSTEM_SPEECH && !self.cloud.providers.iter().any(|p| p.id() == *id) {
                issue(&mut out, "models.speech", "no such provider");
            }
        }
        out
    }

    /// Resets each invalid section to its default and returns what was reset.
    /// Used on load so a bad hand edit never stops Juvo from starting.
    pub fn repair(&mut self) -> Vec<Issue> {
        let issues = self.validate();
        let d = Settings::default();
        for i in &issues {
            let f = i.field.as_str();
            match f {
                "general.hotkey" => self.general.hotkey = d.general.hotkey.clone(),
                "general.wake_sensitivity" => {
                    self.general.wake_sensitivity = d.general.wake_sensitivity
                }
                "general.speech_languages" => {
                    self.general.speech_languages = d.general.speech_languages.clone()
                }
                "general.ui_locale" => self.general.ui_locale = d.general.ui_locale.clone(),
                "modes.default_mode" => self.modes.default_mode = d.modes.default_mode,
                "privacy.audit_retention_days" => {
                    self.privacy.audit_retention_days = d.privacy.audit_retention_days
                }
                "models.idle_unload_secs" => {
                    self.models.idle_unload_secs = d.models.idle_unload_secs
                }
                "models.planner" => self.models.planner = None,
                "models.speech" => self.models.speech = None,
                _ if f.starts_with("safety.") => self.safety = d.safety.clone(),
                _ if f.starts_with("cloud.providers[") => {
                    // Keep the provider but switch it off until the user fixes it.
                    if let Some(idx) = f
                        .strip_prefix("cloud.providers[")
                        .and_then(|r| r.split(']').next())
                        .and_then(|n| n.parse::<usize>().ok())
                    {
                        if let Some(p) = self.cloud.providers.get_mut(idx) {
                            p.enabled = false;
                            p.base_url = None;
                        }
                    }
                }
                _ => {}
            }
        }
        issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::model::CloudProvider;

    #[test]
    fn defaults_are_valid() {
        assert_eq!(Settings::default().validate(), vec![]);
    }

    #[test]
    fn finds_each_problem() {
        let mut s = Settings::default();
        s.general.hotkey = "Space".into();
        s.general.wake_sensitivity = 2.0;
        s.general.ui_locale = "fr-FR".into();
        s.modes.default_mode = Mode::Autopilot;
        s.safety.max_steps = 0;
        s.privacy.audit_retention_days = 0;
        let fields: Vec<String> = s.validate().into_iter().map(|i| i.field).collect();
        assert_eq!(
            fields,
            vec![
                "general.hotkey",
                "general.wake_sensitivity",
                "general.ui_locale",
                "modes.default_mode",
                "safety.max_steps",
                "privacy.audit_retention_days",
            ]
        );
    }

    #[test]
    fn autopilot_default_ok_when_allowed() {
        let mut s = Settings::default();
        s.modes.default_mode = Mode::Autopilot;
        s.modes.autopilot_allowed = true;
        assert!(s.validate().is_empty());
    }

    #[test]
    fn cloud_url_rules() {
        let mut s = Settings::default();
        s.cloud.providers = vec![
            CloudProvider {
                kind: CloudProviderKind::OpenAiCompatible,
                enabled: true,
                base_url: None,
                model: None,
                send_screenshots: true,
            },
            CloudProvider {
                kind: CloudProviderKind::Ollama,
                enabled: true,
                base_url: Some("localhost:11434".into()),
                model: None,
                send_screenshots: false,
            },
            CloudProvider {
                kind: CloudProviderKind::Anthropic,
                enabled: true,
                base_url: None,
                model: None,
                send_screenshots: true,
            },
        ];
        let issues = s.validate();
        assert_eq!(issues.len(), 2);
        let fixed = s.repair();
        assert_eq!(fixed.len(), 2);
        assert!(!s.cloud.providers[0].enabled);
        assert!(!s.cloud.providers[1].enabled);
        assert!(s.cloud.providers[2].enabled);
        assert!(s
            .validate()
            .iter()
            .all(|i| i.field == "cloud.providers[0].base_url"));
    }

    #[test]
    fn a_missing_planner_falls_back_to_the_built_in_model() {
        let mut s = Settings::default();
        s.models.planner = Some("ollama".into());
        assert_eq!(s.repair().len(), 1);
        assert_eq!(s.models.planner, None);

        s.cloud.providers = vec![CloudProvider {
            kind: CloudProviderKind::Ollama,
            enabled: true,
            base_url: None,
            model: None,
            send_screenshots: true,
        }];
        s.models.planner = Some("ollama".into());
        assert!(s.repair().is_empty());
        assert_eq!(s.models.planner.as_deref(), Some("ollama"));
    }

    #[test]
    fn the_computers_own_recogniser_is_a_valid_voice() {
        let mut s = Settings::default();
        s.models.speech = Some(SYSTEM_SPEECH.into());
        assert!(s.repair().is_empty());
        assert_eq!(s.models.speech.as_deref(), Some(SYSTEM_SPEECH));
        // Any other unknown name is still reset.
        s.models.speech = Some("nobody".into());
        assert_eq!(s.repair().len(), 1);
        assert_eq!(s.models.speech, None);
    }

    #[test]
    fn repair_resets_only_bad_values() {
        let mut s = Settings::default();
        s.general.hotkey = "nope".into();
        s.general.wake_word_enabled = false;
        s.safety.max_replans = 99;
        s.safety.max_steps = 10;
        let fixed = s.repair();
        assert_eq!(fixed.len(), 2);
        assert_eq!(s.general.hotkey, "Ctrl+Space");
        assert!(!s.general.wake_word_enabled, "valid value kept");
        assert_eq!(s.safety, Settings::default().safety);
        assert!(s.validate().is_empty());
    }
}
