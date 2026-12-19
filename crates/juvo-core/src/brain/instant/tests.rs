use super::*;
use std::time::Instant;

fn actions(text: &str) -> Vec<Action> {
    match recognize(text) {
        Some(InstantIntent::Actions(a)) => a,
        other => panic!("{text:?} → {other:?}"),
    }
}

fn keys(text: &str) -> Vec<String> {
    match &actions(text)[0] {
        Action::Key { keys, .. } => keys.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn opens_apps_in_english_and_hindi() {
    assert_eq!(
        actions("Open Spotify"),
        vec![Action::Open {
            app: "Spotify".into(),
            why: None
        }]
    );
    assert_eq!(
        actions("hey juvo, launch visual studio code please"),
        vec![Action::Open {
            app: "Visual Studio Code".into(),
            why: None
        }]
    );
    // People say "the", "my" and "app"; no app is called by them.
    for said in [
        "open the calculator",
        "open my calculator",
        "open the calculator app",
        "launch calculator application",
    ] {
        assert_eq!(
            actions(said),
            vec![Action::Open {
                app: "Calculator".into(),
                why: None
            }],
            "{said}"
        );
    }
    assert_eq!(
        actions("open the app"),
        vec![Action::Open {
            app: "App".into(),
            why: None
        }],
        "a name that is only filler is left as it is"
    );
    assert_eq!(
        actions("क्रोम खोलो"),
        vec![Action::Open {
            app: "क्रोम".into(),
            why: None
        }]
    );
}

#[test]
fn quits_apps_by_name() {
    let quit = |app: &str| {
        vec![Action::Quit {
            app: app.into(),
            why: None,
        }]
    };
    for said in [
        "quit chrome",
        "close Chrome",
        "Juvo, close the chrome app please",
        "exit chrome",
    ] {
        assert_eq!(actions(said), quit("Chrome"), "{said}");
    }
    assert_eq!(actions("close the calculator"), quit("Calculator"));
    assert_eq!(actions("chrome बंद करो"), quit("Chrome"));
    assert_eq!(actions("क्रोम बंद कर दो"), quit("क्रोम"));
}

#[test]
fn closing_things_on_screen_is_not_quitting_an_app() {
    // The tab chord, as before.
    assert_eq!(keys("close tab"), vec!["ctrl", "w"]);
    assert_eq!(keys("टैब बंद करो"), vec!["ctrl", "w"]);
    // Things on screen go to the planner; never guessed as an app name.
    for said in [
        "close window",
        "close this window",
        "close the window",
        "close this",
        "close it",
        "close all tabs",
        "exit full screen",
        "quit this app",
        "close the app",
        "close the dialog",
        "close chrome and open safari",
        "close",
    ] {
        assert!(
            !matches!(
                recognize(said),
                Some(InstantIntent::Actions(ref a)) if matches!(a[..], [Action::Quit { .. }])
            ),
            "{said}"
        );
    }
}

#[test]
fn scrolling_with_amounts() {
    assert_eq!(
        actions("scroll down"),
        vec![scroll(ScrollDirection::Down, 3)]
    );
    assert_eq!(
        actions("scroll up a bit"),
        vec![scroll(ScrollDirection::Up, 1)]
    );
    assert_eq!(
        actions("scroll down 5"),
        vec![scroll(ScrollDirection::Down, 5)]
    );
    assert_eq!(
        actions("scroll down a lot"),
        vec![scroll(ScrollDirection::Down, 10)]
    );
    assert_eq!(
        actions("नीचे स्क्रॉल करो"),
        vec![scroll(ScrollDirection::Down, 3)]
    );
    assert_eq!(keys("page down"), vec!["pagedown"]);
}

#[test]
fn shortcuts() {
    assert_eq!(keys("Copy."), vec!["ctrl", "c"]);
    assert_eq!(keys("new tab"), vec!["ctrl", "t"]);
    assert_eq!(keys("सेव करो"), vec!["ctrl", "s"]);
    assert_eq!(keys("press cmd+shift+t"), vec!["cmd", "shift", "t"]);
    assert_eq!(keys("press enter"), vec!["enter"]);
    assert!(
        recognize("press the big red button").is_none(),
        "not a key chord"
    );
}

#[test]
fn type_keeps_original_case() {
    assert_eq!(
        actions("type Hello World"),
        vec![Action::Type {
            target: None,
            text: "Hello World".into(),
            why: None
        }]
    );
    // Task words inside typed text don't matter.
    assert!(
        matches!(&actions("type salt and pepper")[0], Action::Type { text, .. } if text == "salt and pepper")
    );
}

#[test]
fn system_commands() {
    assert_eq!(
        recognize("mute"),
        Some(InstantIntent::System(SystemCommand::Mute))
    );
    assert_eq!(
        recognize("Volume to 30"),
        Some(InstantIntent::System(SystemCommand::VolumeSet(30)))
    );
    assert_eq!(
        recognize("आवाज़ बढ़ाओ"),
        Some(InstantIntent::System(SystemCommand::VolumeUp))
    );
    assert_eq!(
        recognize("take a screenshot"),
        Some(InstantIntent::System(SystemCommand::Screenshot))
    );
    assert_eq!(
        recognize("स्क्रीनशॉट लो"),
        Some(InstantIntent::System(SystemCommand::Screenshot))
    );
}

#[test]
fn modes_stop_and_again() {
    assert_eq!(recognize("Juvo, stop"), Some(InstantIntent::Stop));
    assert_eq!(
        recognize("teach me"),
        Some(InstantIntent::SetMode(Mode::Teach))
    );
    assert_eq!(recognize("a bit more"), Some(InstantIntent::Again));
    let s = scroll(ScrollDirection::Down, 3);
    assert_eq!(repeat_of(Some(&s)), Some(s));
    assert_eq!(
        repeat_of(Some(&Action::Open {
            app: "X".into(),
            why: None
        })),
        None
    );
    assert_eq!(repeat_of(None), None);
}

#[test]
fn tasks_go_to_the_planner() {
    for t in [
        "open mail and reply to Priya",
        "copy the totals from this spreadsheet into an email",
        "scroll down then click the second result",
        "rename the files in this folder to include today's date",
        "show me how to add a page number in Word",
        "",
    ] {
        assert!(recognize(t).is_none(), "{t:?} should go to the planner");
    }
}

#[test]
fn every_result_is_a_valid_action() {
    for t in [
        "open notes",
        "scroll down",
        "copy",
        "press ctrl+s",
        "type hi",
        "wait",
        "zoom in",
        "go back",
    ] {
        for a in actions(t) {
            a.validate().unwrap_or_else(|e| panic!("{t:?}: {e}"));
            assert!(is_untargeted(&a));
        }
    }
}

#[test]
fn recognition_is_fast() {
    let phrases = [
        "scroll down a bit",
        "open spotify",
        "volume to 30",
        "copy",
        "open mail and reply to priya",
        "नीचे स्क्रॉल करो",
    ];
    let start = Instant::now();
    for _ in 0..1000 {
        for p in phrases {
            let _ = recognize(p);
        }
    }
    let per_call = start.elapsed() / (1000 * phrases.len() as u32);
    assert!(
        per_call.as_millis() < 5,
        "instant intents must stay far below 50 ms ({per_call:?})"
    );
}

#[test]
fn nukta_forms_match_either_way() {
    let precomposed = "\u{0906}\u{0935}\u{093E}\u{095B} \u{092C}\u{0922}\u{093C}\u{093E}\u{0913}"; // आवाज़ बढ़ाओ with precomposed ज़
    let decomposed =
        "\u{0906}\u{0935}\u{093E}\u{091C}\u{093C} \u{092C}\u{0922}\u{093C}\u{093E}\u{0913}";
    assert_eq!(
        recognize(precomposed),
        Some(InstantIntent::System(SystemCommand::VolumeUp))
    );
    assert_eq!(
        recognize(decomposed),
        Some(InstantIntent::System(SystemCommand::VolumeUp))
    );
}
