use super::*;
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
