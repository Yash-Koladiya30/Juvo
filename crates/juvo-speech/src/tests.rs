use super::*;
use juvo_core::wake::WakeWord;
use SpeechLanguage::{English, Hindi};

#[test]
fn parts_are_even_and_cover_everything() {
    assert_eq!(even_parts(0, 10), vec![]);
    assert_eq!(even_parts(10, 10), vec![(0, 10)]);
    assert_eq!(even_parts(25, 10), vec![(0, 8), (8, 16), (16, 25)]);
    let parts = even_parts(1_000_003, 400_000);
    assert_eq!(parts.first().unwrap().0, 0);
    assert_eq!(parts.last().unwrap().1, 1_000_003);
    assert!(parts.windows(2).all(|w| w[0].1 == w[1].0));
    assert!(parts.iter().all(|(a, b)| b - a <= 400_000));
}

#[test]
fn unchosen_languages_fall_back_to_the_users() {
    assert_eq!(nearest_allowed("ur", &[English, Hindi]), Some(Hindi));
    assert_eq!(nearest_allowed("ur", &[English]), Some(English));
    assert_eq!(nearest_allowed("cy", &[English, Hindi]), Some(English));
    assert_eq!(nearest_allowed("cy", &[Hindi, English]), Some(Hindi));
    assert_eq!(nearest_allowed("cy", &[]), None);
    assert_eq!(lang_code("<|hi|>"), "hi");
    assert_eq!(lang_code("en"), "en");
    assert_eq!(from_code("fr"), None);
}

#[test]
fn model_files_are_found_by_name() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        SpeechModelFiles::in_dir(&dir.path().join("missing")),
        Err(SttError::NotInstalled)
    );
    for f in [
        "base-encoder.int8.onnx",
        "base-decoder.int8.onnx",
        "base-decoder.int8.onnx.part",
        "._base-tokens.txt",
    ] {
        std::fs::write(dir.path().join(f), "").unwrap();
    }
    assert_eq!(
        SpeechModelFiles::in_dir(dir.path()),
        Err(SttError::NotInstalled),
        "tokens missing"
    );
    std::fs::write(dir.path().join("base-tokens.txt"), "").unwrap();
    let files = SpeechModelFiles::in_dir(dir.path()).unwrap();
    assert!(files.decoder.ends_with("base-decoder.int8.onnx"));
    assert_eq!(files.vad, None);
    std::fs::write(dir.path().join("silero_vad.onnx"), "").unwrap();
    assert!(SpeechModelFiles::in_dir(dir.path()).unwrap().vad.is_some());
}

#[test]
fn missing_files_are_not_installed() {
    let files = SpeechModelFiles {
        encoder: "/nonexistent/e.onnx".into(),
        decoder: "/nonexistent/d.onnx".into(),
        tokens: "/nonexistent/t.txt".into(),
        vad: None,
    };
    assert!(matches!(
        LocalStt::load("x", files),
        Err(SttError::NotInstalled)
    ));
}

/// Runs a real model on speech made by the macOS `say` command. Manual:
/// `JUVO_TEST_SPEECH_MODEL=/folder cargo test -p juvo-speech local_stt_smoke -- --ignored --nocapture`
#[test]
#[ignore = "needs a speech model folder; run manually"]
fn local_stt_smoke() {
    let dir = std::env::var("JUVO_TEST_SPEECH_MODEL").expect("set JUVO_TEST_SPEECH_MODEL");
    let files = SpeechModelFiles::in_dir(Path::new(&dir)).unwrap();
    assert!(files.vad.is_some(), "put silero_vad.onnx in the folder too");
    let stt = LocalStt::load("test", files).unwrap();

    // Silence and noise-free quiet are not speech.
    let quiet = Utterance::new(vec![0.0; 3 * 16_000]);
    assert_eq!(stt.transcribe(&quiet, &[English, Hindi]).unwrap().text, "");

    let Some(spoken) = say("Open the calculator and scroll down.", None) else {
        eprintln!("no `say` command here; skipped the spoken part");
        return;
    };
    let start = std::time::Instant::now();
    let t = stt.transcribe(&spoken, &[English, Hindi]).unwrap();
    let took = start.elapsed();
    let heard = t.text.to_lowercase();
    assert!(
        heard.contains("calculator") && heard.contains("scroll"),
        "heard {} chars",
        heard.len()
    );
    assert_eq!(t.language, Some(English));
    eprintln!(
        "stt smoke ok: {:.1?} of speech in {took:.1?}",
        spoken.duration()
    );
}

/// Speech from the macOS `say` command as 16 kHz mono, or `None` elsewhere.
fn say(text: &str, voice: Option<&str>) -> Option<Utterance> {
    let dir = tempfile::tempdir().ok()?;
    let out = dir.path().join("say.wav");
    let mut cmd = std::process::Command::new("/usr/bin/say");
    if let Some(v) = voice {
        cmd.args(["-v", v]);
    }
    let ok = cmd
        .args(["--file-format=WAVE", "--data-format=LEI16@16000", "-o"])
        .arg(&out)
        .arg(text)
        .status()
        .ok()?;
    if !ok.success() {
        return None;
    }
    let bytes = std::fs::read(&out).ok()?;
    let data = bytes.windows(4).position(|w| w == b"data")? + 8;
    let samples = bytes[data..]
        .chunks_exact(2)
        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
        .collect();
    Some(Utterance::new(samples))
}

#[test]
fn sensitivity_maps_to_a_sane_threshold() {
    assert!((threshold_for(0.0) - 0.35).abs() < 1e-6);
    assert!((threshold_for(0.5) - 0.20).abs() < 1e-6);
    assert!((threshold_for(1.0) - 0.05).abs() < 1e-6);
    assert!(
        threshold_for(0.2) > threshold_for(0.8),
        "more sensitive means a lower bar"
    );
    assert_eq!(threshold_for(f32::NAN), threshold_for(0.5));
    assert_eq!(threshold_for(7.0), threshold_for(1.0));
}

/// Feeds speech in microphone-sized pieces, with quiet before and after.
fn wakes(wake: &mut LocalWake, speech: &Utterance) -> usize {
    wake.reset();
    let mut audio = vec![0.0; 8_000];
    audio.extend_from_slice(speech.samples());
    audio.extend(vec![0.0; 24_000]);
    audio.chunks(1_600).filter(|c| wake.heard(c)).count()
}

/// Manual: `JUVO_TEST_WAKE_MODEL=/folder cargo test -p juvo-speech wake_smoke -- --ignored --nocapture`
#[test]
#[ignore = "needs the wake word model folder; run manually"]
fn wake_smoke() {
    let dir = std::env::var("JUVO_TEST_WAKE_MODEL").expect("set JUVO_TEST_WAKE_MODEL");
    let files = WakeModelFiles::in_dir(Path::new(&dir)).unwrap();
    assert!(files.encoder.to_string_lossy().contains("int8"));
    let mut wake = LocalWake::load(&files, 0.5).unwrap();
    assert_eq!(
        wakes(&mut wake, &Utterance::new(vec![0.0; 48_000])),
        0,
        "silence"
    );
    if say("test", None).is_none() {
        eprintln!("no `say` command here; skipped the spoken part");
        return;
    }
    let mut report = String::new();
    let (mut hits, mut tries, mut false_wakes) = (0, 0, 0);
    for voice in ["Samantha", "Daniel", "Rishi", "Aman", "Tara"] {
        for phrase in ["Hey Juvo", "Hey Juvo, open the calculator."] {
            let Some(a) = say(phrase, Some(voice)) else {
                continue;
            };
            let n = wakes(&mut wake, &a);
            tries += 1;
            hits += usize::from(n >= 1);
            report.push_str(&format!("{voice}/{}:{n} ", phrase.len()));
        }
        for other in [
            "Hey, could you open the door for me?",
            "Hello, how are you doing today?",
            "They do move slowly.",
            "Hey Judy, hello!",
        ] {
            let Some(a) = say(other, Some(voice)) else {
                continue;
            };
            false_wakes += wakes(&mut wake, &a);
        }
    }
    eprintln!("wake smoke: {hits} of {tries} heard, {false_wakes} false wakes   {report}");
    // Two of the five system voices are known to be missed (docs/PLAN.md log).
    assert!(hits * 10 >= tries * 6, "wake phrase missed too often");
    assert!(false_wakes <= 1, "too many false wakes");
}

/// How much of one processor core the wake word needs. Manual:
/// `JUVO_TEST_WAKE_MODEL=/folder cargo test --release -p juvo-speech wake_cost -- --ignored --nocapture`
#[test]
#[ignore = "needs the wake word model folder; run manually"]
fn wake_cost() {
    use juvo_core::wake::{WakeSession, WakeTiming};
    let dir = std::env::var("JUVO_TEST_WAKE_MODEL").expect("set JUVO_TEST_WAKE_MODEL");
    let files = WakeModelFiles::in_dir(Path::new(&dir)).unwrap();
    let minute = 60 * SAMPLE_RATE as usize;
    // A quiet room with a little noise, and a room where someone talks all the time.
    let quiet: Vec<f32> = (0..minute)
        .map(|i| if i % 2 == 0 { 0.001 } else { -0.001 })
        .collect();
    let talk = say(
        "They do move slowly, and nobody here is asking the computer for anything at all.",
        None,
    );
    let cost = |audio: &[f32]| {
        let wake = LocalWake::load(&files, 0.5).unwrap();
        let mut session = WakeSession::new(Box::new(wake), WakeTiming::default());
        let start = std::time::Instant::now();
        for piece in audio.chunks(1_600) {
            let _ = session.feed(piece);
        }
        100.0 * start.elapsed().as_secs_f64() / (audio.len() as f64 / f64::from(SAMPLE_RATE))
    };
    let quiet_cost = cost(&quiet);
    eprintln!("wake cost, quiet room: {quiet_cost:.2} % of one core");
    assert!(quiet_cost < 2.0, "idle listening must stay under 2 %");
    if let Some(talk) = talk {
        let chatter: Vec<f32> = talk
            .samples()
            .iter()
            .copied()
            .cycle()
            .take(minute)
            .collect();
        eprintln!(
            "wake cost, constant talking: {:.2} % of one core",
            cost(&chatter)
        );
    }
}
