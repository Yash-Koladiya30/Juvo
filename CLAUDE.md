# Juvo

@docs/SPEC.md
@docs/PLAN.md

## Clean-room rule

Never open, read, fetch, clone or copy code, UI, assets, prompts or formats from Freefall, OpenAI Skydive or any other screen-agent project. Everything in Juvo must be original.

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
