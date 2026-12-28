---
name: multi-agent-cli-workflow
description: >-
  Coordinate cross-agent design audits, code reviews, and implementation
  delegation using external CLI agents (codex exec, claude -p) alongside local
  host verification on Windows. Use when the user asks to review, plan, or
  implement with Codex/Astra or Claude Code CLI.
---

# Multi-Agent CLI Delegation & Audit Workflow

## 1. Language & Role Allocation

- **Prompts to external CLI agents and subagents**: Always write in **English** to minimize token usage.
- **Reports to the user**: Always write in **Korean**.
- **Role split**: Assign hard backend/architecture design & audits to top-tier models (e.g., Codex/Astra, Claude Code, Carbon) and lighter test harnesses/repetitive test code to lighter models or host execution to preserve quota.
- **Quota handoff**: When one CLI hits a quota window, note the reset time and cleanly hand off the next stage to the available CLI without losing scope or redoing committed work.

## 2. Windows Sandbox Constraints (Codex CLI)

When running `codex exec` on Windows, account for these sandbox limits:

1. **No network access**: If a task adds or updates Cargo/npm dependencies (e.g., `boa_engine`), run `cargo fetch` or `pnpm install` on the **host first** so the sandbox builds offline cleanly.
2. **`pnpm` unavailable in sandbox PATH**: Delegate Rust edits and `cargo test`/`cargo clippy` inside the sandbox, then run `pnpm check` and `pnpm test:run` on the **host** after the agent returns.
3. **Windows Credential Manager / registry tests**: Tests touching OS keychains/registry may fail inside the Codex sandbox; re-run them on the **host** to confirm pass before committing.

## 3. Clean Handoff & Commit Hygiene

- Scope each delegated slice narrowly (exact files, acceptance tests, and explicit list of untouched pre-existing dirty files).
- After an external agent completes edits, always run host-side verification (`cargo fmt --all --check`, `cargo clippy`, `cargo test`, `export-bindings` 0-diff, `pnpm check`, `pnpm test:run`) before committing only the slice's files locally.
