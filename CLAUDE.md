# Juvo

@docs/SPEC.md
@docs/PLAN.md
@docs/HANDOFF.md

When the owner says "continue", follow docs/HANDOFF.md (How to resume → Next step), then the work loop below.

## Competitor study rule

- Freefall (MIT, github.com/walidboulanouar/freefall) may be read to understand its features, architecture and pitfalls. Findings live in `docs/research/freefall.md`; prefer that over re-reading.
- Study, don't copy: never paste or translate its code, prompts, UI, wording, assets, names or wire/command formats. Juvo's designs and implementations are written from scratch.
- Keep reference clones outside the repo (scratchpad only) and never run or build them.
- OpenAI Skydive and other closed products: public information only.
- Commits and PRs carry no AI/Claude attribution lines.

## Work loop

1. Take the first unchecked task in `docs/PLAN.md`.
2. Implement it with tests.
3. Run the checks until they pass.
4. Tick the task and add a line under "Log" (date, task, notes).
5. Commit with a clear message.
6. Go to the next task.

If a decision only the owner can make blocks you, write it under "Questions for owner" in `docs/PLAN.md` and continue with other tasks.

## Checks before every commit

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
pnpm lint && pnpm typecheck && pnpm test
```

## Hard rules

- Tests must never control the real mouse or keyboard; use `FakePlatform`.
- Every action passes through `guard/` before `hands/`.
- Never log screen content, typed text or audio.
- Secrets live only in the OS keychain.
