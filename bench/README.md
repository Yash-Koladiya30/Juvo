# Juvo benchmarks

Measures local models on Juvo's own tasks: success rate, first-action latency, speed and
memory. The results decide each hardware tier's default planner model (SPEC §5.7).

Tasks run through the real pipeline (planner → guard → hands → verify) on scripted apps in
memory. Nothing touches the real screen, mouse or keyboard.

## Use

```sh
cargo run --release -p juvo-bench -- tasks             # list the tasks
cargo run --release -p juvo-bench -- check             # play the reference solutions, no model
cargo run --release -p juvo-bench -- models            # list candidate models
cargo run --release -p juvo-bench -- download <model>  # fetch and verify weights
cargo run --release -p juvo-bench -- run <model>       # run all tasks and save the results
cargo run --release -p juvo-bench -- speech <model>    # measure a speech model (macOS)
cargo run --release -p juvo-bench -- pick              # write per-tier defaults
cargo run --release -p juvo-bench -- replay <file>     # summarise a timing log
```

Models Juvo does not ship can run the same tasks:

```sh
cargo run --release -p juvo-bench -- servers                # find AI servers on this computer
cargo run --release -p juvo-bench -- sign-in                # sign in with ChatGPT in the browser
cargo run --release -p juvo-bench -- run chatgpt/<model>    # counts towards your ChatGPT plan
cargo run --release -p juvo-bench -- run ollama/qwen3.5:4b
cargo run --release -p juvo-bench -- run lm-studio/<model>
cargo run --release -p juvo-bench -- run server/<model> --url http://127.0.0.1:1337/v1   # Jan etc.
ANTHROPIC_API_KEY=… cargo run --release -p juvo-bench -- run anthropic/claude-opus-5-5
```

OpenAI (`openai/<model>`, `OPENAI_API_KEY`) and Gemini (`gemini/<model>`, `GEMINI_API_KEY`) work
the same way. Cloud runs cost money. These results never become a tier's default.

Always use `--release`; debug builds give meaningless timings. Close other heavy apps first.
`run <model> --only <task> --show` prints what the model writes, to see why a task fails.

## Files

| Path                           | What                                          | In git |
| ------------------------------ | --------------------------------------------- | ------ |
| `bench/results/*.json`         | one result per model, OS and tier             | yes    |
| `bench/results/speech/*.json`  | one result per speech model, OS and tier      | yes    |
| `bench/timings/*.jsonl`        | per-action timings for `replay`               | no     |
| `bench/models/`                | downloaded weights                            | no     |
| `crates/juvo-core/models.json` | the manifest: candidates and per-tier default | yes    |

Results and timings hold numbers and task names only, never screen content.

## How a default is chosen

- A tier's default comes only from results measured on that tier's hardware.
- The best success rate wins. Models within 5 points of it count as equal, and the one with
  the fastest median first action is chosen.

## Speech models

`speech <model>` plays 16 short requests (US, British and Indian English voices, and a Hindi
voice) to a speech model and records the share of letters heard right, whether the language
was recognised, the time a typical request takes, load time and memory. Both languages are
allowed, as in the app's default settings.

- The speech comes from the macOS `say` command, so this runs on macOS only for now. It needs
  the voices Samantha, Daniel, Rishi and Lekha (System Settings → Accessibility → Spoken
  Content → System voice → Manage Voices).
- Synthetic voices are easier than real ones, and the Hindi phrases are very short. Use the
  numbers to compare models with each other, not as real-world accuracy.
- Results go to `bench/results/speech/`. `pick` only considers models that recognise speech
  faster than it is spoken, then chooses the best average of English and Hindi; models within
  5 points count as equal and the fastest of them wins.

## Adding a task

Add a `Scenario` in `src/scenarios.rs` with a `passed` check that looks at what happened, not
at what the model claims, and a reference `solution`. The tests prove the solution passes and
that simply claiming to be done does not. Bump `SUITE` in `src/report.rs` when tasks change,
so old and new results are never compared.

## Limits

- The planner currently reads element lists only, so vision is not measured yet.
- Scripted screens change instantly; real apps add their own delays on top.
