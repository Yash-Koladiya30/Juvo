//! Skills: a task Juvo did once, saved so it can be done again without the
//! planner. A skill holds the phrases that start it and its steps; each
//! step names its target the way a person would ("the button Save in the
//! dialog Export"), never by a position on the screen or a number from one
//! snapshot. Replaying a step still goes through the guard, and a step
//! whose target is not there hands the request back to the planner.

use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::action::{Action, Target};
use crate::eyes::{ElementList, NumberedElement};
use crate::platform::Role;

/// The version of the skill file format.
pub const SKILL_VERSION: u32 = 1;
pub const MAX_STEPS: usize = 40;
pub const MAX_PHRASES: usize = 12;
const MAX_NAME_CHARS: usize = 60;
/// Stands where a step's element number was; element numbers start at 1.
const PLACEHOLDER: u32 = 1;
const MAX_PHRASE_CHARS: usize = 200;

/// A thing on screen, named so it can be found again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selector {
    pub role: Role,
    pub name: String,
    /// The named container it sits in, to tell identical controls apart.
    #[serde(default)]
    pub context: Option<String>,
}

impl Selector {
    fn of(e: &NumberedElement) -> Option<Self> {
        let name = e.name.trim();
        // Something without a name cannot be found again by name.
        (!name.is_empty()).then(|| Self {
            role: e.role.clone(),
            name: name.to_owned(),
            context: e.context.clone(),
        })
    }

    /// The element this names in a snapshot: the same role and name, in the
    /// same container if that tells two apart. `None` when it is not there
    /// or cannot be told from another.
    pub fn find(&self, list: &ElementList) -> Option<u32> {
        let same = |e: &&NumberedElement| e.role == self.role && e.name.trim() == self.name;
        let named: Vec<&NumberedElement> = list.elements.iter().filter(same).collect();
        match named.as_slice() {
            [] => None,
            [one] => Some(one.id),
            many => {
                let there: Vec<_> = many.iter().filter(|e| e.context == self.context).collect();
                match there.as_slice() {
                    [one] => Some(one.id),
                    _ => None,
                }
            }
        }
    }
}

/// One step: the action as Juvo carried it out, and what it was aimed at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillStep {
    /// Any element number in here is a placeholder; `target` says what is meant.
    pub action: Action,
    #[serde(default)]
    pub target: Option<Selector>,
}

fn element_id(action: &Action) -> Result<Option<u32>, ()> {
    let target = match action {
        Action::Click { target, .. } => Some(target),
        Action::Type { target, .. } | Action::Scroll { target, .. } => target.as_ref(),
        _ => None,
    };
    match target {
        None => Ok(None),
        Some(Target::Element { id }) => Ok(Some(*id)),
        // A place on the screen is not a thing that can be found again.
        Some(Target::Point { .. }) => Err(()),
    }
}

fn with_id(action: &Action, id: u32) -> Action {
    let mut a = action.clone();
    match &mut a {
        Action::Click { target, .. } => *target = Target::Element { id },
        Action::Type { target, .. } | Action::Scroll { target, .. } => {
            *target = Some(Target::Element { id });
        }
        _ => {}
    }
    a
}

impl SkillStep {
    /// A step for an action that was carried out, with the element it was
    /// aimed at. `None` when the step cannot be repeated from a recipe:
    /// talk (`say`, `done`), a click on a bare screen position, a target
    /// without a name, or typing into a password field (a skill never
    /// holds a secret).
    pub fn record(action: &Action, target: Option<&NumberedElement>) -> Option<Self> {
        if matches!(action, Action::Say { .. } | Action::Done { .. }) {
            return None;
        }
        let aimed = element_id(action).ok()?;
        let selector = match (aimed, target) {
            (None, _) => None,
            (Some(_), Some(e)) => {
                let secure = e.states.secure || e.role == Role::SecureField;
                if secure && matches!(action, Action::Type { .. }) {
                    return None;
                }
                Some(Selector::of(e)?)
            }
            (Some(_), None) => return None,
        };
        Some(Self {
            action: if selector.is_some() {
                with_id(action, PLACEHOLDER)
            } else {
                action.clone()
            },
            target: selector,
        })
    }

    /// The action to carry out on this screen, or `None` when its target is
    /// not there.
    pub fn on(&self, list: &ElementList) -> Option<Action> {
        match &self.target {
            None => Some(self.action.clone()),
            Some(selector) => selector.find(list).map(|id| with_id(&self.action, id)),
        }
    }

    /// The step in words, for the list of a skill's steps: what will be
    /// done, to what, and any text or keys, so nothing in a skill is hidden
    /// from the person about to run it.
    pub fn describe(&self) -> String {
        let on = self.target.as_ref().map(|t| {
            let role = format!("{:?}", t.role).to_lowercase();
            match &t.context {
                Some(c) => format!("{role} “{}” in “{c}”", t.name),
                None => format!("{role} “{}”", t.name),
            }
        });
        match (&self.action, on) {
            (Action::Click { .. }, Some(on)) => format!("Click {on}"),
            (Action::Type { text, .. }, Some(on)) => format!("Type “{text}” into {on}"),
            (Action::Type { text, .. }, None) => format!("Type “{text}”"),
            (Action::Key { keys, .. }, _) => format!("Press {}", keys.join(" + ")),
            (
                Action::Scroll {
                    direction, amount, ..
                },
                on,
            ) => {
                let way = format!("{direction:?}").to_lowercase();
                match on {
                    Some(on) => format!("Scroll {way} {amount} in {on}"),
                    None => format!("Scroll {way} {amount}"),
                }
            }
            (Action::Open { app, .. }, _) => format!("Open {app}"),
            (Action::Quit { app, .. }, _) => format!("Quit {app}"),
            (Action::Wait { .. }, _) => "Wait".into(),
            _ => "Step".into(),
        }
    }

    /// Whether the step needs to see the screen.
    pub fn is_targeted(&self) -> bool {
        self.target.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skill {
    pub version: u32,
    /// Names the skill's file; letters, digits and dashes.
    pub id: String,
    pub name: String,
    /// What the user says to start it.
    pub phrases: Vec<String>,
    pub steps: Vec<SkillStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SkillError {
    #[error("this is not a Juvo skill")]
    NotASkill,
    #[error("this skill was made by a newer Juvo")]
    TooNew,
    #[error("the skill has no name")]
    NoName,
    #[error("the skill has no phrase to start it")]
    NoPhrase,
    #[error("the skill has no steps, or too many")]
    Steps,
    #[error("the skill could not be saved")]
    Storage,
}

/// Lower case, without punctuation, single spaces: how phrases are compared.
pub fn normalise(phrase: &str) -> String {
    phrase
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn slug(name: &str) -> String {
    let s: String = normalise(name)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s = s.trim_matches('-').to_owned();
    if s.is_empty() {
        "skill".into()
    } else {
        s.chars().take(40).collect()
    }
}

impl Skill {
    /// A new skill from a finished task: the request becomes its first
    /// phrase.
    pub fn new(name: &str, request: &str, steps: Vec<SkillStep>) -> Result<Self, SkillError> {
        let skill = Self {
            version: SKILL_VERSION,
            id: slug(name),
            name: name.trim().chars().take(MAX_NAME_CHARS).collect(),
            phrases: vec![request.trim().chars().take(MAX_PHRASE_CHARS).collect()],
            steps,
        };
        skill.check()?;
        Ok(skill)
    }

    /// The rules every skill must meet, saved here or imported.
    pub fn check(&self) -> Result<(), SkillError> {
        if self.version > SKILL_VERSION {
            return Err(SkillError::TooNew);
        }
        if self.version == 0 || self.id != slug(&self.id) {
            return Err(SkillError::NotASkill);
        }
        if self.name.trim().is_empty() || self.name.chars().count() > MAX_NAME_CHARS {
            return Err(SkillError::NoName);
        }
        let phrases_ok = !self.phrases.is_empty()
            && self.phrases.len() <= MAX_PHRASES
            && self
                .phrases
                .iter()
                .all(|p| !normalise(p).is_empty() && p.chars().count() <= MAX_PHRASE_CHARS);
        if !phrases_ok {
            return Err(SkillError::NoPhrase);
        }
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(SkillError::Steps);
        }
        for step in &self.steps {
            // The same rules as for an action from the planner, and no talk.
            let talk = matches!(step.action, Action::Say { .. } | Action::Done { .. });
            let aimed = element_id(&step.action).map_err(|()| SkillError::NotASkill)?;
            if talk || step.action.validate().is_err() || aimed.is_some() != step.target.is_some() {
                return Err(SkillError::NotASkill);
            }
        }
        Ok(())
    }

    /// Reads a skill from text someone exported. Nothing in it is trusted:
    /// it is checked like any other, and the caller shows it to the user
    /// step by step before it is saved or run.
    pub fn import(text: &str) -> Result<Self, SkillError> {
        let skill: Self = serde_json::from_str(text).map_err(|_| SkillError::NotASkill)?;
        skill.check()?;
        Ok(skill)
    }

    pub fn export(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Whether `request` is one of this skill's phrases, give or take
    /// case, punctuation and "please".
    pub fn matches(&self, request: &str) -> bool {
        let said = normalise(request);
        let said = said.strip_prefix("please ").unwrap_or(&said);
        let said = said.strip_suffix(" please").unwrap_or(said);
        !said.is_empty() && self.phrases.iter().any(|p| normalise(p) == said)
    }
}

/// The skill a request starts, if exactly one does. Two skills with the
/// same phrase start neither: Juvo does not guess which one was meant.
pub fn matching<'a>(skills: &'a [Skill], request: &str) -> Option<&'a Skill> {
    let mut found = skills.iter().filter(|s| s.matches(request));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// The folder of skill files, one JSON file each.
#[derive(Debug, Clone)]
pub struct SkillStore {
    dir: PathBuf,
}

impl SkillStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// Every readable skill, by name. A broken file is left out, not fatal.
    pub fn list(&self) -> Vec<Skill> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut skills: Vec<Skill> = entries
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| fs::read_to_string(e.path()).ok())
            .filter_map(|text| Skill::import(&text).ok())
            .collect();
        skills.sort_by_key(|s| s.name.to_lowercase());
        skills
    }

    /// Saves a skill. A new one whose id is taken gets a number added.
    pub fn save(&self, mut skill: Skill, new: bool) -> Result<Skill, SkillError> {
        skill.check()?;
        fs::create_dir_all(&self.dir).map_err(|_| SkillError::Storage)?;
        if new {
            let base = skill.id.clone();
            let mut n = 2;
            while self.path(&skill.id).exists() {
                skill.id = format!("{base}-{n}");
                n += 1;
            }
        }
        let part = self.path(&skill.id).with_extension("json.part");
        fs::write(&part, skill.export()).map_err(|_| SkillError::Storage)?;
        fs::rename(part, self.path(&skill.id)).map_err(|_| SkillError::Storage)?;
        Ok(skill)
    }

    pub fn get(&self, id: &str) -> Option<Skill> {
        // The id names a file: only our own kind of name is looked up.
        (id == slug(id))
            .then(|| fs::read_to_string(self.path(id)).ok())?
            .and_then(|text| Skill::import(&text).ok())
    }

    pub fn delete(&self, id: &str) -> io::Result<()> {
        if id != slug(id) {
            return Ok(());
        }
        match fs::remove_file(self.path(id)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
