//! The model manifest: which model files exist, their checksums, and which
//! hardware tiers they suit. Defaults are chosen by the `bench/` suite and
//! written here, never hard-coded elsewhere.

use serde::{Deserialize, Serialize};

use crate::settings::HardwareTier;

pub const MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelRole {
    Planner,
    Decider,
    SpeechToText,
    WakeWord,
    TextToSpeech,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelFile {
    /// File name stored on disk, inside the model's folder.
    pub name: String,
    pub url: String,
    /// Lowercase hex SHA-256.
    pub sha256: String,
    pub size: u64,
    /// For a `.tar.bz2` archive: the files to take out of it, by file name.
    /// They are stored in the model's folder and the archive is removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unpack: Vec<String>,
}

impl ModelFile {
    /// llama.cpp's naming convention for multimodal projector files.
    pub fn is_projector(&self) -> bool {
        self.name.starts_with("mmproj")
    }

    /// The names this entry leaves on disk once installed.
    pub fn installed_names(&self) -> Vec<&str> {
        if self.unpack.is_empty() {
            vec![&self.name]
        } else {
            self.unpack.iter().map(String::as_str).collect()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub role: ModelRole,
    pub license: String,
    /// Tiers this model is the default for (decided by benchmark).
    #[serde(default)]
    pub default_for: Vec<HardwareTier>,
    /// Tiers that can run it at all.
    pub tiers: Vec<HardwareTier>,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub context_tokens: Option<u32>,
    pub files: Vec<ModelFile>,
}

impl ModelEntry {
    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// The file holding the model itself.
    pub fn weights(&self) -> Option<&ModelFile> {
        self.files.iter().find(|f| !f.is_projector())
    }

    /// The image projector a vision model needs next to its weights.
    pub fn projector(&self) -> Option<&ModelFile> {
        self.files.iter().find(|f| f.is_projector())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub models: Vec<ModelEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("manifest is not valid: {0}")]
    Parse(String),
    #[error("manifest version {0} is not supported")]
    Version(u32),
    #[error("{id}: {problem}")]
    Invalid { id: String, problem: String },
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl Manifest {
    /// The manifest shipped with this build (`crates/juvo-core/models.json`).
    pub fn bundled() -> Result<Self, ManifestError> {
        Self::parse(include_str!("../../models.json"))
    }

    pub fn parse(json: &str) -> Result<Self, ManifestError> {
        let m: Manifest =
            serde_json::from_str(json).map_err(|e| ManifestError::Parse(e.to_string()))?;
        m.validate()?;
        Ok(m)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.version != MANIFEST_VERSION {
            return Err(ManifestError::Version(self.version));
        }
        let mut ids = std::collections::HashSet::new();
        for m in &self.models {
            let bad = |p: &str| ManifestError::Invalid {
                id: m.id.clone(),
                problem: p.into(),
            };
            if !safe_name(&m.id) {
                return Err(bad("id must be a plain file-safe name"));
            }
            if !ids.insert(&m.id) {
                return Err(bad("duplicate id"));
            }
            if m.files.is_empty() {
                return Err(bad("no files"));
            }
            if m.weights().is_none() {
                return Err(bad("no model weights"));
            }
            if m.vision && m.projector().is_none() {
                return Err(bad("vision models need a projector file"));
            }
            if m.default_for.iter().any(|t| !m.tiers.contains(t)) {
                return Err(bad("default for a tier it cannot run on"));
            }
            for f in &m.files {
                if !safe_name(&f.name) {
                    return Err(bad("file name must be a plain file-safe name"));
                }
                if !f.unpack.is_empty() && !f.name.ends_with(".tar.bz2") {
                    return Err(bad("only .tar.bz2 archives can be unpacked"));
                }
                if f.unpack.iter().any(|n| !safe_name(n)) {
                    return Err(bad("unpacked names must be plain file-safe names"));
                }
                if !f.url.starts_with("https://") {
                    return Err(bad("file URLs must use https"));
                }
                if !is_hex64(&f.sha256) {
                    return Err(bad("sha256 must be 64 lowercase hex characters"));
                }
                if f.size == 0 {
                    return Err(bad("file size missing"));
                }
            }
        }
        for role in [
            ModelRole::Planner,
            ModelRole::Decider,
            ModelRole::SpeechToText,
            ModelRole::WakeWord,
            ModelRole::TextToSpeech,
        ] {
            for tier in [HardwareTier::T1, HardwareTier::T2, HardwareTier::T3] {
                let n = self
                    .models
                    .iter()
                    .filter(|m| m.role == role && m.default_for.contains(&tier))
                    .count();
                if n > 1 {
                    return Err(ManifestError::Invalid {
                        id: format!("{role:?}/{tier:?}"),
                        problem: "more than one default".into(),
                    });
                }
            }
        }
        Ok(())
    }

    /// The default model for a role on a tier, if the benchmark picked one.
    pub fn default_for(&self, role: ModelRole, tier: HardwareTier) -> Option<&ModelEntry> {
        self.models
            .iter()
            .find(|m| m.role == role && m.default_for.contains(&tier))
    }

    /// The model to install for a role on this machine: the tier's measured
    /// default, else the default of the nearest smaller tier (a tier nobody
    /// has measured yet can still run what a smaller one runs), else the
    /// first model that fits.
    pub fn recommended(&self, role: ModelRole, tier: HardwareTier) -> Option<&ModelEntry> {
        let smaller: &[HardwareTier] = match tier {
            HardwareTier::T3 => &[HardwareTier::T3, HardwareTier::T2, HardwareTier::T1],
            HardwareTier::T2 => &[HardwareTier::T2, HardwareTier::T1],
            HardwareTier::T1 => &[HardwareTier::T1],
        };
        smaller
            .iter()
            .find_map(|t| {
                self.default_for(role, *t)
                    .filter(|m| m.tiers.contains(&tier))
            })
            .or_else(|| {
                self.models
                    .iter()
                    .find(|m| m.role == role && m.tiers.contains(&tier))
            })
    }

    /// The model to use for a role on this machine, among those `installed`:
    /// the tier's measured default when it is there, otherwise the last
    /// installed one that can run on the tier (the manifest lists each
    /// role's models from smallest to largest).
    pub fn installed_choice(
        &self,
        role: ModelRole,
        tier: HardwareTier,
        installed: impl Fn(&ModelEntry) -> bool,
    ) -> Option<&ModelEntry> {
        self.default_for(role, tier)
            .filter(|m| installed(m))
            .or_else(|| {
                self.models
                    .iter()
                    .rev()
                    .find(|m| m.role == role && m.tiers.contains(&tier) && installed(m))
            })
    }

    pub fn get(&self, id: &str) -> Option<&ModelEntry> {
        self.models.iter().find(|m| m.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    fn json(models: &str) -> String {
        format!(r#"{{"version":1,"models":[{models}]}}"#)
    }

    fn entry(id: &str, default_for: &str, url: &str, sha: &str) -> String {
        format!(
            r#"{{"id":"{id}","name":"N","role":"planner","license":"Apache-2.0","default_for":[{default_for}],"tiers":["t1","t2"],"files":[{{"name":"m.gguf","url":"{url}","sha256":"{sha}","size":10}}]}}"#
        )
    }

    #[test]
    fn parses_and_finds_defaults() {
        let m = Manifest::parse(&json(&entry(
            "small",
            r#""t1""#,
            "https://x.example/m.gguf",
            SHA,
        )))
        .unwrap();
        assert_eq!(
            m.default_for(ModelRole::Planner, HardwareTier::T1)
                .unwrap()
                .id,
            "small"
        );
        assert!(m
            .default_for(ModelRole::Planner, HardwareTier::T2)
            .is_none());
        assert_eq!(m.get("small").unwrap().total_size(), 10);
    }

    #[test]
    fn bundled_manifest_is_valid_and_pinned() {
        let m = Manifest::bundled().unwrap();
        assert!(!m.models.is_empty());
        for e in &m.models {
            assert!(!e.weights().unwrap().is_projector());
            assert_eq!(e.vision, e.projector().is_some(), "{}", e.id);
            for f in &e.files {
                // A fixed commit, so a file can never change under its checksum.
                assert!(!f.url.contains("/main/"), "{}", f.url);
            }
        }
    }

    #[test]
    fn rejects_bad_manifests() {
        let cases = [
            json(&entry("../evil", "", "https://x/m", SHA)),
            json(&entry("a", "", "http://x/m", SHA)),
            json(&entry("a", "", "https://x/m", "ABC")),
            json(&entry("a", r#""t3""#, "https://x/m", SHA)),
            json(&format!(
                "{},{}",
                entry("a", r#""t1""#, "https://x/m", SHA),
                entry("b", r#""t1""#, "https://x/m", SHA)
            )),
            json(&format!(
                "{},{}",
                entry("a", "", "https://x/m", SHA),
                entry("a", "", "https://x/m", SHA)
            )),
            json(&entry("a", "", "https://x/m", SHA).replace("m.gguf", "mmproj-m.gguf")),
            json(
                &entry("a", "", "https://x/m", SHA)
                    .replace(r#""files""#, r#""vision":true,"files""#),
            ),
            r#"{"version":2,"models":[]}"#.to_string(),
            r#"{"version":1,"models":[],"extra":1}"#.to_string(),
        ];
        for c in cases {
            assert!(Manifest::parse(&c).is_err(), "{c}");
        }
    }

    #[test]
    fn installed_choice_prefers_the_measured_default() {
        let m = Manifest::bundled().unwrap();
        let (role, tier) = (ModelRole::Planner, HardwareTier::T1);
        let default = m
            .default_for(role, tier)
            .expect("T1 planner default")
            .id
            .clone();
        let planners: Vec<&str> = m
            .models
            .iter()
            .filter(|x| x.role == role && x.tiers.contains(&tier))
            .map(|x| x.id.as_str())
            .collect();
        assert_eq!(
            m.installed_choice(role, tier, |_| true).unwrap().id,
            default
        );
        assert_eq!(m.installed_choice(role, tier, |_| false), None);
        // Without the default, the largest installed one that fits.
        let pick = m.installed_choice(role, tier, |x| x.id != default).unwrap();
        assert_eq!(
            pick.id,
            *planners.iter().rev().find(|id| **id != default).unwrap()
        );
        // Never a model of another role.
        let only_speech = m.installed_choice(role, tier, |x| x.role == ModelRole::SpeechToText);
        assert_eq!(only_speech, None);
    }

    #[test]
    fn unpack_rules() {
        let file = |name: &str, unpack: &str| {
            format!(
                r#"{{"version":1,"models":[{{"id":"a","name":"N","role":"wake_word","license":"MIT","tiers":["t1"],"files":[{{"name":"{name}","url":"https://x.example/f","sha256":"{}","size":10,"unpack":[{unpack}]}}]}}]}}"#,
                "0".repeat(64)
            )
        };
        let ok = Manifest::parse(&file("m.tar.bz2", r#""a.onnx","tokens.txt""#)).unwrap();
        assert_eq!(
            ok.models[0].files[0].installed_names(),
            vec!["a.onnx", "tokens.txt"]
        );
        assert!(
            Manifest::parse(&file("m.zip", r#""a.onnx""#)).is_err(),
            "only tar.bz2"
        );
        assert!(
            Manifest::parse(&file("m.tar.bz2", r#""../a.onnx""#)).is_err(),
            "no paths"
        );
        // Files without `unpack` are written back without the field.
        let plain = Manifest::parse(&file("m.gguf", "")).unwrap();
        assert!(!serde_json::to_string(&plain).unwrap().contains("unpack"));
        assert_eq!(plain.models[0].files[0].installed_names(), vec!["m.gguf"]);
    }

    #[test]
    fn recommended_falls_back_to_a_smaller_tiers_choice() {
        let m = Manifest::bundled().unwrap();
        let t2 = m
            .default_for(ModelRole::Planner, HardwareTier::T2)
            .unwrap()
            .id
            .clone();
        // Nobody has measured T3 yet: it gets what T2 runs.
        assert!(m
            .default_for(ModelRole::Planner, HardwareTier::T3)
            .is_none());
        assert_eq!(
            m.recommended(ModelRole::Planner, HardwareTier::T3)
                .unwrap()
                .id,
            t2
        );
        // Speech has no T1 default: the first speech model that fits.
        let speech = m
            .recommended(ModelRole::SpeechToText, HardwareTier::T1)
            .unwrap();
        assert_eq!(speech.role, ModelRole::SpeechToText);
        assert!(speech.tiers.contains(&HardwareTier::T1));
        assert!(m
            .recommended(ModelRole::WakeWord, HardwareTier::T1)
            .is_some());
        assert!(m
            .recommended(ModelRole::TextToSpeech, HardwareTier::T2)
            .is_none());
    }
}
