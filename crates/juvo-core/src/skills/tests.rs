use super::*;
use crate::eyes::ListOptions;
use crate::platform::fake::fixture;
use crate::platform::ScrollDirection;
use crate::platform::{AccessibilityTree, TreeScope};

fn screen() -> ElementList {
    let p = fixture::platform();
    let tree = p.snapshot(&TreeScope::FocusedWindow).unwrap();
    ElementList::from_tree(&tree, &ListOptions::default())
}

fn named<'a>(list: &'a ElementList, name: &str) -> &'a NumberedElement {
    list.elements.iter().find(|e| e.name == name).unwrap()
}

fn click(id: u32) -> Action {
    Action::Click {
        target: Target::Element { id },
        why: Some("press it".into()),
    }
}

fn typing(id: Option<u32>, text: &str) -> Action {
    Action::Type {
        target: id.map(|id| Target::Element { id }),
        text: text.into(),
        why: None,
    }
}

fn save_steps(list: &ElementList) -> Vec<SkillStep> {
    let (name, save) = (named(list, "Name"), named(list, "Save"));
    vec![
        SkillStep::record(&typing(Some(name.id), "Priya"), Some(name)).unwrap(),
        SkillStep::record(&click(save.id), Some(save)).unwrap(),
    ]
}

#[test]
fn a_step_remembers_its_target_by_name_not_by_number() {
    let list = screen();
    let save = named(&list, "Save");
    let step = SkillStep::record(&click(save.id), Some(save)).unwrap();
    assert_eq!(step.target.as_ref().unwrap().name, "Save");
    // The number from that snapshot is not kept.
    assert_eq!(step.action, click(1));
    // On a screen it finds the element again, whatever its number is now.
    assert_eq!(step.on(&list), Some(click(save.id)));
    assert!(step.is_targeted());
}

#[test]
fn steps_without_a_target_are_kept_as_they_are() {
    let key = Action::Key {
        keys: vec!["ctrl".into(), "s".into()],
        why: None,
    };
    let step = SkillStep::record(&key, None).unwrap();
    assert_eq!(step.target, None);
    assert_eq!(step.on(&ElementList::default()), Some(key));
    let open = Action::Open {
        app: "Calculator".into(),
        why: None,
    };
    assert!(!SkillStep::record(&open, None).unwrap().is_targeted());
    // Typing into whatever has the focus.
    assert!(SkillStep::record(&typing(None, "hello"), None).is_some());
}

#[test]
fn what_cannot_be_repeated_from_a_recipe_is_not_recorded() {
    let list = screen();
    let password = named(&list, "Password");
    // A skill never holds what was typed into a password field.
    assert_eq!(
        SkillStep::record(&typing(Some(password.id), "hunter2"), Some(password)),
        None
    );
    // Clicking a password field is fine; nothing secret is in that.
    assert!(SkillStep::record(&click(password.id), Some(password)).is_some());
    // A bare place on the screen.
    let at = Action::Click {
        target: Target::Point { x: 10.0, y: 20.0 },
        why: None,
    };
    assert_eq!(SkillStep::record(&at, None), None);
    // Talk.
    assert_eq!(
        SkillStep::record(&Action::Say { text: "hi".into() }, None),
        None
    );
    assert_eq!(
        SkillStep::record(
            &Action::Done {
                summary: "ok".into()
            },
            None
        ),
        None
    );
    // An element that was not found again when the step ran.
    assert_eq!(SkillStep::record(&click(3), None), None);
}

#[test]
fn a_target_that_is_gone_or_doubtful_is_not_guessed() {
    let list = screen();
    let gone = Selector {
        role: Role::Button,
        name: "Publish".into(),
        context: None,
    };
    assert_eq!(gone.find(&list), None);
    // The right name with the wrong role is a different thing.
    let wrong = Selector {
        role: Role::CheckBox,
        name: "Save".into(),
        context: None,
    };
    assert_eq!(wrong.find(&list), None);
    // Two with the same role and name: only the container tells them apart.
    let mut twice = list.clone();
    let mut copy = named(&list, "Save").clone();
    copy.id = 99;
    copy.context = Some("Other dialog".into());
    twice.elements.push(copy);
    let save = Selector::of(named(&list, "Save")).unwrap();
    assert_eq!(save.find(&twice), Some(named(&list, "Save").id));
    let nowhere = Selector {
        context: Some("Third place".into()),
        ..save
    };
    assert_eq!(nowhere.find(&twice), None);
}

#[test]
fn a_skill_starts_on_its_phrases_only() {
    let list = screen();
    let mut skill = Skill::new("Save Priya", "Save Priya's details.", save_steps(&list)).unwrap();
    assert_eq!(skill.id, "save-priya");
    assert!(skill.matches("save priya's details"));
    assert!(skill.matches("  Please SAVE Priya's details!  "));
    assert!(!skill.matches("save Rohan's details"));
    assert!(!skill.matches("save"));
    assert!(!skill.matches(""));
    skill.phrases.push("do the Priya thing".into());
    assert!(skill.matches("Do the Priya thing"));
    let other = Skill::new("Other", "do the priya thing", save_steps(&list)).unwrap();
    let all = [skill.clone(), other];
    // Two skills on one phrase: neither starts.
    assert!(matching(&all, "do the Priya thing").is_none());
    assert_eq!(
        matching(&all, "save priya's details").map(|s| s.id.as_str()),
        Some("save-priya")
    );
    assert!(matching(&all, "open the calculator").is_none());
}

#[test]
fn a_skill_must_be_well_formed() {
    let list = screen();
    let steps = save_steps(&list);
    assert_eq!(
        Skill::new("  ", "x", steps.clone()).unwrap_err(),
        SkillError::NoName
    );
    assert_eq!(
        Skill::new("N", " ?! ", steps.clone()).unwrap_err(),
        SkillError::NoPhrase
    );
    assert_eq!(Skill::new("N", "x", vec![]).unwrap_err(), SkillError::Steps);
    let many = vec![steps[1].clone(); MAX_STEPS + 1];
    assert_eq!(Skill::new("N", "x", many).unwrap_err(), SkillError::Steps);
    // A Hindi name still gives a usable file name.
    assert_eq!(
        Skill::new("रिपोर्ट", "रिपोर्ट बनाओ", steps).unwrap().id,
        "skill"
    );
}

#[test]
fn exported_skills_come_back_and_bad_ones_are_refused() {
    let list = screen();
    let skill = Skill::new("Save Priya", "save Priya", save_steps(&list)).unwrap();
    assert_eq!(Skill::import(&skill.export()).unwrap(), skill);
    assert_eq!(Skill::import("hello").unwrap_err(), SkillError::NotASkill);
    assert_eq!(Skill::import("{}").unwrap_err(), SkillError::NotASkill);
    let change = |from: &str, to: &str| skill.export().replace(from, to);
    assert_eq!(
        Skill::import(&change("\"version\": 1", "\"version\": 99")).unwrap_err(),
        SkillError::TooNew
    );
    // A file name that would leave the skills folder.
    assert_eq!(
        Skill::import(&change("\"save-priya\"", "\"../../evil\"")).unwrap_err(),
        SkillError::NotASkill
    );
    // An action the planner could not send either.
    assert_eq!(
        Skill::import(&change("\"act\": \"click\"", "\"act\": \"erase_disk\"")).unwrap_err(),
        SkillError::NotASkill
    );
    // A step aimed at a screen position, or a target with nothing naming it.
    let mut odd = skill.clone();
    odd.steps[1].action = Action::Click {
        target: Target::Point { x: 1.0, y: 2.0 },
        why: None,
    };
    assert_eq!(
        Skill::import(&odd.export()).unwrap_err(),
        SkillError::NotASkill
    );
    let mut bare = skill.clone();
    bare.steps[1].target = None;
    assert_eq!(
        Skill::import(&bare.export()).unwrap_err(),
        SkillError::NotASkill
    );
    let mut talk = skill.clone();
    talk.steps.push(SkillStep {
        action: Action::Say { text: "hi".into() },
        target: None,
    });
    assert_eq!(
        Skill::import(&talk.export()).unwrap_err(),
        SkillError::NotASkill
    );
    // Scrolling is a step like any other.
    let mut scroll = skill;
    scroll.steps.push(SkillStep {
        action: Action::Scroll {
            target: None,
            direction: ScrollDirection::Down,
            amount: 3,
            why: None,
        },
        target: None,
    });
    assert!(Skill::import(&scroll.export()).is_ok());
}

#[test]
fn skills_are_kept_as_files_listed_by_name_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let store = SkillStore::new(dir.path().join("skills"));
    assert!(store.list().is_empty());
    let list = screen();
    let first = store
        .save(
            Skill::new("Weekly report", "do my weekly report", save_steps(&list)).unwrap(),
            true,
        )
        .unwrap();
    // The same name again gets its own file.
    let second = store
        .save(
            Skill::new("Weekly report", "weekly report again", save_steps(&list)).unwrap(),
            true,
        )
        .unwrap();
    assert_eq!(
        (first.id.as_str(), second.id.as_str()),
        ("weekly-report", "weekly-report-2")
    );
    store
        .save(
            Skill::new("Archive mail", "archive my mail", save_steps(&list)).unwrap(),
            true,
        )
        .unwrap();
    let names: Vec<String> = store.list().into_iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        vec!["Archive mail", "Weekly report", "Weekly report"]
    );
    // Renaming keeps the file.
    let mut renamed = first.clone();
    renamed.name = "Friday report".into();
    assert_eq!(store.save(renamed, false).unwrap().id, "weekly-report");
    assert_eq!(store.get("weekly-report").unwrap().name, "Friday report");
    assert_eq!(store.list().len(), 3);
    // A broken file does not hide the others.
    std::fs::write(dir.path().join("skills").join("broken.json"), "{").unwrap();
    assert_eq!(store.list().len(), 3);
    store.delete("weekly-report").unwrap();
    store.delete("weekly-report").unwrap();
    assert!(store.get("weekly-report").is_none());
    // Names that are not ours are never looked up or deleted.
    assert!(store.get("../settings").is_none());
    store.delete("../settings").unwrap();
    assert_eq!(store.list().len(), 2);
}

#[test]
fn a_step_says_in_words_what_it_does() {
    let list = screen();
    let steps = save_steps(&list);
    assert!(steps[0].describe().starts_with("Type “Priya” into "));
    assert!(steps[0].describe().contains("“Name”"));
    assert!(steps[1].describe().starts_with("Click button “Save”"));
    let key = SkillStep::record(
        &Action::Key {
            keys: vec!["ctrl".into(), "s".into()],
            why: None,
        },
        None,
    )
    .unwrap();
    assert_eq!(key.describe(), "Press ctrl + s");
    let open = SkillStep::record(
        &Action::Open {
            app: "Notes".into(),
            why: None,
        },
        None,
    )
    .unwrap();
    assert_eq!(open.describe(), "Open Notes");
}
