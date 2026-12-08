# CIO Server Manager

Desktop app built with Tauri 2, React/TypeScript/Tailwind and Rust. It manages 4D Server, Nginx, Node.js and PostgreSQL on macOS and Windows. The UI and user-facing messages are in French. See README.md for features and architecture.

## Verification loop (run until it is all green)

```bash
scripts/verify.sh                 # quick: tsc, vitest, vite build, rustfmt, clippy -D warnings, unit + integration tests
scripts/verify.sh --all --strict  # + Windows cross-check, release build, app launch test, real launchd agent test; fails if an integration test was skipped
```

- Exit code 0 means everything passed. Logs for each step are in `.verify/<step>.log`. Read the failing log, fix it, rerun.
- Run `--all --strict` after any Rust change, and always before saying the work is done.
- The script sets up PATH itself. In an ad hoc shell, prefix commands with `export PATH=/opt/homebrew/opt/rustup/bin:$HOME/.nvm/versions/node/v22.22.3/bin:$PATH`. The default `node` on this Mac is v16, which is too old, and `cargo` is not on PATH by default.
- Integration tests (`src-tauri/tests/integration.rs`) spawn real node, nginx and postgres processes from Homebrew. They return early with `"… absent : test ignoré"` when a tool is missing, which is why `--strict` exists.
- `--launchd` (included in `--all` on macOS) sets `CIO_TEST_LAUNCHD=1`: `fourd_service_mode_launchd_agent` creates and then removes a real agent `fr.cio.servermanager.4d.test-launchd-*` in `~/Library/LaunchAgents`, using a fake `4D` binary compiled with `cc`. Agent sync (`Manager::reconcile_agents`) runs only when `manage_agents` is true, which only the app sets. Never enable it in tests: it removes agents that are not in the config.
- Windows cannot be run here. The `windows-check` step runs clippy for `x86_64-pc-windows-msvc` with a stub `llvm-rc` (check only, it does not produce a usable binary). Real Windows builds come from GitHub Actions (`.github/workflows/build.yml`).
- After `--build`, make sure no test instance of "CIO Server Manager" is left running (`pgrep -fl "CIO Server Manager"`).

## Conventions

- Rust format: `src-tauri/rustfmt.toml` (max_width 140). Clippy must pass with `-D warnings` on macOS and on the Windows target.
- Each service kind implements `ServiceAdapter` (`src-tauri/src/services/`). Orchestration is in `manager.rs`. OS-specific code goes in `platform/{unix,macos,windows}.rs`.
- Add a Tauri command in `commands.rs`, register it in `lib.rs`, then mirror it in `src/api/client.ts` and `src/api/types.ts`.

## Safety rules (from the spec, do not relax)

- Never run arbitrary commands. Pass arguments separately; never go through a shell. Node commands are allowlisted (`ALLOWED_PROGRAMS`).
- Never stop a process that is not identified: PID plus start time must match, and a process the app did not start must be identified as `Certain`. A forced stop requires explicit confirmation.
- Store passwords only in the OS keychain (`secrets.rs`). Exports must strip secrets (`sanitized_for_export`).
- Never modify a service's own config files automatically. Do not stop services when the app exits unless that option is enabled.
- 4D command-line options must match the official documentation (`OPTIONS_V19`/`OPTIONS_V20` in `services/fourd.rs`). Never invent options.

Do not commit unless the user asks.
