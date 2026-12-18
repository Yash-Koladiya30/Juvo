//! `juvo-bench`: measures models on Juvo's own tasks. See `bench/README.md`.

mod apps;
mod memory;
mod reference;
mod report;
mod runner;
mod scenarios;
mod servers;
mod speech;

use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use juvo_core::brain::clock::{ms_since, TimingLog};
use juvo_core::brain::model::Model;
use juvo_core::hardware;
use juvo_core::models::{Downloader, Manifest, ModelEntry, ModelRole};
use juvo_core::providers::discover::find_local_servers;
use juvo_core::stop::StopToken;
use juvo_llm::{LocalModel, LocalModelConfig};
use juvo_speech::{LocalStt, SpeechModelFiles};

use report::{Machine, RunReport};

const USAGE: &str = "\
usage: juvo-bench <command>

  tasks                     list the benchmark tasks
  check                     play the reference solutions, without a model
  models                    list the models in the manifest
  download <model>          fetch and verify a model's weights
  servers                   find AI servers running on this computer
  sign-in [--other]         sign in with ChatGPT, to use your plan (--other: another account)
  sign-out                  end that sign-in
  run <model>               run every task and save the results
                            (a manifest model, or chatgpt/<model>, ollama/<model>, lm-studio/<model>,
                            anthropic/<model>, openai/<model>, gemini/<model>,
                            server/<model>; cloud models cost money and take their
                            key from ANTHROPIC_API_KEY, OPENAI_API_KEY, GEMINI_API_KEY)
      --url <address>       where the server is, if not at its usual address
      --only <task>         run one task (nothing is saved)
      --show                print what the model writes
  speech <model>            measure a speech model on spoken English and Hindi requests
  pick                      choose each measured tier's default planner and speech model
  replay <timings.jsonl>    summarise a timing log against the targets

Files: bench/models (downloads), bench/results (results).
";

type Res<T> = Result<T, Box<dyn Error>>;

fn out(text: &str) -> io::Result<()> {
    io::stdout().lock().write_all(text.as_bytes())
}

fn bench_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn manifest_path() -> PathBuf {
    bench_dir().join("../crates/juvo-core/models.json")
}

fn load_manifest() -> Res<Manifest> {
    Ok(Manifest::parse(&fs::read_to_string(manifest_path())?)?)
}

/// The planner reads element lists, not pictures, so the projector is left out.
fn weights_only(entry: &ModelEntry) -> ModelEntry {
    let mut e = entry.clone();
    e.files.retain(|f| !f.is_projector());
    e.vision = false;
    e
}

fn find(manifest: &Manifest, id: &str) -> Res<ModelEntry> {
    manifest
        .get(id)
        .map(|m| {
            if m.role == ModelRole::Planner {
                weights_only(m)
            } else {
                m.clone()
            }
        })
        .ok_or_else(|| format!("no model {id:?} in the manifest; see `juvo-bench models`").into())
}

fn downloader() -> Downloader {
    Downloader::new(bench_dir().join("models"), StopToken::new())
}

fn download(id: &str) -> Res<()> {
    let entry = find(&load_manifest()?, id)?;
    let mut last = 0;
    downloader().download(&entry, &mut |p| {
        let percent = p.downloaded * 100 / p.total.max(1);
        if percent >= last + 10 || percent == 100 && last != 100 {
            last = percent;
            let _ = out(&format!("{percent} %\n"));
        }
    })?;
    out(&format!("{id} is ready\n"))?;
    Ok(())
}

fn machine() -> Machine {
    let hw = hardware::detect();
    Machine {
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        ram_gb: hw.total_ram_bytes as f64 / (1u64 << 30) as f64,
        gpus: hw.gpus.iter().map(|g| g.name.clone()).collect(),
        logical_cpus: hw.logical_cpus,
        tier: hardware::tier_for(&hw),
    }
}

fn load_local(id: &str) -> Res<Box<dyn Model>> {
    let entry = find(&load_manifest()?, id)?;
    if entry.role != ModelRole::Planner {
        return Err(format!(
            "{id} is not a planner model; for speech use `juvo-bench speech {id}`"
        )
        .into());
    }
    let dl = downloader();
    if !dl.is_installed(&entry) {
        return Err(format!("{id} is not downloaded; run `juvo-bench download {id}`").into());
    }
    let weights = entry.weights().ok_or("model has no weights")?;
    Ok(Box::new(LocalModel::load(LocalModelConfig::new(
        dl.model_dir(&entry).join(&weights.name),
    ))?))
}

fn run(id: &str, url: Option<&str>, only: Option<&str>, show: bool) -> Res<()> {
    let start = Instant::now();
    let model = match id.split_once('/') {
        Some((provider, name)) => servers::connect_to(provider, name, url)?,
        None => load_local(id)?,
    };
    let load_ms = ms_since(start);

    let mut records = Vec::new();
    for s in scenarios::all() {
        if only.is_some_and(|o| o != s.id) {
            continue;
        }
        if show {
            eprintln!("\n--- {}: {}", s.id, s.request);
        }
        records.push(runner::run_scenario(&s, model.as_ref(), show));
    }
    if records.is_empty() {
        return Err("no such task; see `juvo-bench tasks`".into());
    }
    let timings: Vec<_> = records.iter().flat_map(|r| r.timings.clone()).collect();
    let report = RunReport::new(id, machine(), load_ms, memory::peak_bytes(), records);
    out(&report.render())?;
    if only.is_none() {
        let tier = format!("{:?}", report.machine.tier).to_lowercase();
        // Model names may hold characters a file name cannot.
        let safe = id.replace(['/', ':', '@'], "-");
        let name = format!("{safe}.{}-{tier}", report.machine.os);
        let dir = bench_dir().join("results");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{name}.json"));
        fs::write(&path, serde_json::to_string_pretty(&report)? + "\n")?;
        let log_path = bench_dir().join("timings").join(format!("{name}.jsonl"));
        let _ = fs::remove_file(&log_path);
        let log = TimingLog::new(&log_path);
        for t in &timings {
            log.append(t)?;
        }
        out(&format!(
            "saved {}\nsaved {}\n",
            path.display(),
            log_path.display()
        ))?;
    }
    Ok(())
}

/// Measures one speech model and saves the result.
fn speech(id: &str) -> Res<()> {
    let entry = find(&load_manifest()?, id)?;
    if entry.role != ModelRole::SpeechToText {
        return Err(format!("{id} is not a speech model; see `juvo-bench models`").into());
    }
    let dl = downloader();
    if !dl.is_installed(&entry) {
        return Err(format!("{id} is not downloaded; run `juvo-bench download {id}`").into());
    }
    let start = Instant::now();
    let stt = LocalStt::load(id, SpeechModelFiles::in_dir(&dl.model_dir(&entry))?)?;
    let load_ms = ms_since(start);
    // Test speech is made here, used once and removed with the folder.
    let scratch = tempfile::tempdir()?;
    let records = speech::measure(&stt, scratch.path())?;
    let report = speech::SpeechReport::new(id, machine(), load_ms, memory::peak_bytes(), records);
    out(&report.render())?;
    let tier = format!("{:?}", report.machine.tier).to_lowercase();
    let dir = bench_dir().join("results").join("speech");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.{}-{tier}.json", report.machine.os));
    fs::write(&path, serde_json::to_string_pretty(&report)? + "\n")?;
    out(&format!("saved {}\n", path.display()))?;
    Ok(())
}

/// Proves the suite and the pipeline work on this machine, without a model.
fn check() -> Res<()> {
    let records: Vec<_> = scenarios::all()
        .iter()
        .map(|s| runner::run_scenario(s, &reference::Reference::new(s.solution), false))
        .collect();
    let failed: Vec<&str> = records
        .iter()
        .filter(|r| !r.passed)
        .map(|r| r.id.as_str())
        .collect();
    if !failed.is_empty() {
        return Err(format!("reference solutions failed: {}", failed.join(", ")).into());
    }
    let timings: Vec<_> = records.iter().flat_map(|r| r.timings.clone()).collect();
    out(&format!(
        "all {} tasks solved by their reference solutions; pipeline time alone:\n{}",
        records.len(),
        report::render_timings(&timings)
    ))?;
    Ok(())
}

fn read_reports<T: serde::de::DeserializeOwned>(dir: &Path) -> Res<Vec<T>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut reports = Vec::new();
    for f in fs::read_dir(dir)? {
        let path = f?.path();
        let hidden = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if !hidden && path.extension().is_some_and(|e| e == "json") {
            let r = serde_json::from_str(&fs::read_to_string(&path)?)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            reports.push(r);
        }
    }
    Ok(reports)
}

fn pick() -> Res<()> {
    let mut manifest = load_manifest()?;
    let results = bench_dir().join("results");
    let runs: Vec<RunReport> = read_reports(&results)?;
    let choices = report::pick(&manifest, &runs);
    let heard: Vec<speech::SpeechReport> = read_reports(&results.join("speech"))?;
    let speech_choices = speech::pick(&manifest, &heard);
    if choices.is_empty() && speech_choices.is_empty() {
        return Err("no usable results yet; run `juvo-bench run <model>` first".into());
    }
    for c in &choices {
        out(&format!(
            "planner {:?}: {} ({:.0} % success, first action {:.0} ms)\n",
            c.tier,
            c.model,
            c.success_rate * 100.0,
            c.first_action_p50
        ))?;
    }
    for c in &speech_choices {
        out(&format!(
            "speech {:?}: {} ({:.0} % of words right, typical request {:.0} ms)\n",
            c.tier,
            c.model,
            c.accuracy * 100.0,
            c.decode_ms_p50
        ))?;
    }
    report::apply(&mut manifest, &choices);
    speech::apply(&mut manifest, &speech_choices);
    manifest.validate()?;
    fs::write(
        manifest_path(),
        serde_json::to_string_pretty(&manifest)? + "\n",
    )?;
    Ok(())
}

fn command(args: &[String]) -> Res<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["tasks"] => {
            for s in scenarios::all() {
                out(&format!(
                    "{:<24} {:<10} {}\n",
                    s.id,
                    s.skill.name(),
                    s.request
                ))?;
            }
        }
        ["models"] => {
            let dl = downloader();
            for m in &load_manifest()?.models {
                let w = weights_only(m);
                out(&format!(
                    "{:<20} {:>5.1} GB  {:<12} {}{}\n",
                    m.id,
                    w.total_size() as f64 / 1e9,
                    m.license,
                    if dl.is_installed(&w) {
                        "downloaded"
                    } else {
                        ""
                    },
                    if m.default_for.is_empty() {
                        String::new()
                    } else {
                        format!("  default for {:?}", m.default_for)
                    }
                ))?;
            }
        }
        ["download", id] => download(id)?,
        ["run", id, rest @ ..] => {
            let show = rest.contains(&"--show");
            let option = |name| {
                let at = rest.iter().position(|a| *a == name)?;
                rest.get(at + 1).copied()
            };
            run(id, option("--url"), option("--only"), show)?;
        }
        ["servers"] => out(&servers::render(&find_local_servers()))?,
        ["sign-in"] => out(&servers::sign_in(false)?)?,
        ["sign-in", "--other"] => out(&servers::sign_in(true)?)?,
        ["sign-out"] => out(&servers::sign_out()?)?,
        ["speech", id] => speech(id)?,
        ["check"] => check()?,
        ["pick"] => pick()?,
        ["replay", path] => out(&report::render_timings(&TimingLog::new(path).read()?))?,
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = command(&args) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
