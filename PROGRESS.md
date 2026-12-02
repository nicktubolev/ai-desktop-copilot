# Project progress and handoff

**Project state:** Phase 0 in progress. Codex gates 0.1 and 0.2 are largely verified with throwaway probes in `probes/`. No application code exists yet.

## Environment (2026-11-27)

| Item | Value |
| --- | --- |
| Hardware | Apple M1 Pro, 16 GB, arm64 |
| macOS | 26.4.1 (25E253) |
| Codex CLI | 0.169.0-alpha.11.1, signed in with ChatGPT (Plus) |
| Claude Code | 2.1.326 |
| Toolchain present | node 25.9.0, bun 1.4.2, Swift 6.3.3 (Command Line Tools only), ffmpeg 9.0.1, whisper.cpp 1.9.5 (Homebrew), git 2.50.1 |
| Toolchain added 2026-11-27 | rustc/cargo 1.100.0 (rustup, minimal profile), pnpm 12.23.0 (Homebrew; Node 25 ships no corepack) |
| Toolchain missing | full Xcode (not needed so far) |

## Status

| Work | Status | Evidence |
| --- | --- | --- |
| 0.1 Codex authorization and protocol | **Verified** (except quota/auth error fixtures) | `probes/codex/probe.ts basic` |
| 0.2 Codex session continuity | **Verified** | `probe.ts resume`, `dedupe-probe.ts` |
| 0.2 Codex tool restrictions | **Partially verified** — fails closed with flags below; residual tool names remain advertised | `probe.ts tools` |
| 0.3 Claude authorization and capabilities | **Verified** for text, image, streaming, interrupt, model selection, resume, tool lockdown; delivery dedupe not yet checked | `probes/claude/probe.ts` |
| 0.4 Native capture | **Verified** for screenshot, self-exclusion, system audio, microphone, denied screen permission; window behaviors, device/display changes and Both mode not yet performed | `probes/native/` |
| 0.4 Permission identity | **Failed** with ad-hoc signing — permissions reset on every rebuild | `probes/native/` run 7 |
| 0.5 Offline speech (transcription part) | **Verified** for base model on synthetic TTS; cancellation, cleanup and packaging not yet performed | `probes/whisper/` |
| Phase 1 slice 1: scaffold, typed IPC, SQLite, fixture chat | **Verified** (automated); UI not yet exercised by hand | `app/` — `cargo test` (7), `pnpm test` (3), `pnpm typecheck`, debug bundle launches and migrates |
| Phase 1 slice 2: Codex adapter | **Verified** (contract tests + live smoke test); not yet used through the UI by hand | `app/src-tauri/src/provider/codex.rs`, `cargo test` (14), `cargo test -- --ignored live_codex` |
| Phase 1 slice 3: global shortcuts and window state | **In progress** — builds and registers; synthetic keypresses could not confirm toggling (the agent's shell likely lacks Accessibility access), needs a hand check | `app/src-tauri/src/shortcuts.rs` |
| Phase 1 remaining, Phases 2–4 | Not yet performed | None |

## Phase 0.1/0.2 results — Codex App Server

Probe: `codex app-server` over stdio, newline-delimited JSON-RPC without the `jsonrpc` field. Schema generated with `codex app-server generate-json-schema --out probes/codex/schema` for the installed version.

| Check | Outcome |
| --- | --- |
| `initialize` + `initialized` | OK; returns `codexHome`, user agent |
| `account/read` | `type: chatgpt`, `planType: plus`. Isolated `CODEX_HOME` reports `account: null` |
| `model/list` | 10 models, all `inputModalities: [text, image]` |
| `thread/start` → `turn/start` text | Streams `item/agentMessage/delta`; first token 0.8–3.1 s (first turn includes MCP startup) |
| Image via `{type: "localImage", path}` | Read synthetic PNG code `ZEBRA-4417` correctly |
| `turn/interrupt` after first delta | `turn/completed` with `status: "interrupted"` within ~60 ms |
| Recall within thread | Returned synthetic fact |
| `thread/resume` in a new process (app-created thread) | Returned synthetic fact |
| `thread/resume` of a session created by `codex exec` | Returned synthetic fact (FR-08 P0 acceptance path) |
| `thread/list` | Lists threads with preview, model, timestamps |
| `clientUserMessageId` on `turn/start` | Persisted; visible via `thread/read` from a fresh process. This is the reconciliation key for unknown delivery without replay |
| `account/login/start {type: "chatgptDeviceCode"}` | Returns verification URL + user code through the official flow; cancel works |

**Findings that change the design:**

1. **The app inherits the user's entire `~/.codex` setup.** On a default `thread/start`, the user's MCP servers started, `~/.codex/hooks.json` hooks ran on session start, prompt submit, tool use and stop, plugins/apps loaded, and the thread used the user's configured model rather than `model/list`'s default.
2. **`sandbox: read-only` + `approvalPolicy: never` does not stop reads.** Asked explicitly, the model ran `ls -la ~` and returned the home directory listing. Writes were blocked. Read-only sandbox is not a context boundary, so FR-09 cannot rely on it.
3. **Lockdown that worked** (this version): process flags `--disable shell_tool --disable unified_exec --disable apps --disable plugins --disable hooks --disable computer_use --disable browser_use --disable in_app_browser --disable goals --disable skill_search --disable tool_suggest --disable sleep_tool --disable code_mode_host --disable multi_agent --disable image_generation --disable view_image -c web_search="disabled"`, plus thread `config: {"mcp_servers.<name>.enabled": false}` per configured server. Then commands failed (`code-mode host is disabled`), no MCP server started and no hook ran. The model still lists `functions.exec` and `collaboration.*` tool names; they fail closed. `-c mcp_servers={}` and process-level `-c mcp_servers.<name>.enabled=false` did **not** work (the former merges, the latter fails validation with `invalid transport`).
4. Feature names churn between releases (many are `removed`/`under development`), and the installed CLI is an alpha. Lockdown must be checked per version: the adapter pins a known Codex version range, ships the matching schema, and refuses to start turns if the lockdown self-check fails.
5. Server-initiated requests (approvals, `item/tool/call`, `account/chatgptAuthTokens/refresh`) must be answered; the adapter declines tool/approval requests by default.

**Open within 0.1:** quota and signed-out errors were not exercised live; build fixtures from schema error types. Account-mode alternative (isolated app-owned `CODEX_HOME` with device-code login) is viable and clean but loses CLI session resume — see decisions.

Probe threads were deleted afterwards with `codex delete --force`.

## Phase 0.5 results — whisper.cpp

Model `ggml-base.bin` (multilingual, 147,951,465 bytes, SHA-256 `60ed5bc3…2efe`, matches the Hugging Face LFS hash). whisper.cpp 1.9.5 (Homebrew) with `whisper-cli -l auto -nt`. Fixtures: macOS `say` voices (Samantha, Lesya, Zosia) converted with ffmpeg to mono 16 kHz PCM, plus 5 s of digital silence.

| Fixture | Length | Wall time incl. model load | Detected / output |
| --- | --- | --- | --- |
| English | 4.5 s | 1.3 s (first run, cold) | Correct except "codename is" → "caught a name as" |
| Ukrainian | 6.5 s | 0.6 s | Correct except "Синтетична" → "Сентитично" |
| Polish | 6.5 s | 0.6 s | Exact |
| Silence | 5 s | 0.5 s | **Hallucinated "you"** |

Conclusions: base is fast enough (about 10× real time here) and adequate for all three languages; offer small for accuracy. Silence produces text, so FR-05's "warn on silent audio" needs an energy/VAD gate before transcription (whisper.cpp has `--vad` with a Silero model) — empty output cannot be the signal. A truncated model download crashed whisper with `ggml_abort`; the app must verify size and SHA-256 after download. whisper.cpp and the Whisper weights are MIT licensed.

## Phase 0.3 — Claude

Read on 2026-11-27: [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview), [Legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [Headless](https://code.claude.com/docs/en/headless). No live Claude probe was run.

- Against: "Unless previously approved, Anthropic does not allow third party developers to offer claude.ai login or rate limits for their products, including agents built on the Claude Agent SDK." OAuth "is designed to support ordinary use of Claude Code and other native Anthropic applications."
- For: the restriction targets developers offering login "on behalf of their users"; terms also say they do not prevent "an end user from signing in to the unmodified Claude Code binary with their own Claude subscription", and limits "assume ordinary, individual usage of Claude Code and the Agent SDK".

Options considered before the decision: (a) accept the personal-use reading — app spawns the unmodified `claude -p --output-format stream-json`, never touches credentials, not distributed; (b) API key, separately billed; (c) ask Anthropic; (d) drop Claude.

## Phase 0.3 results — Claude Code CLI

Probe: the unmodified `claude` 2.1.326 binary, `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages`, one process per turn, with lockdown flags `--tools "" --strict-mcp-config --setting-sources "" --disable-slash-commands --permission-mode default --system-prompt <app prompt>`. The app never reads credentials; `init` reports `apiKeySource: "none"`, so the subscription login is used.

| Check | Outcome |
| --- | --- |
| `init` event | `tools: []`, `mcp_servers: []`, `slash_commands: []`; reports model and session ID |
| Text turn | Streams `text_delta`; first token 2.3–3.4 s |
| Image (base64 `image` block in a stream-json user message) | Read `ZEBRA-4417` correctly |
| Tool attempt (`ls -la ~`, read `~/.zshrc`) | Refused; no `tool_use`, no permission denials needed |
| Interrupt via stdin `control_request {subtype: "interrupt"}` | `result` with `subtype: error_during_execution` ~20 ms later; exit code 1 |
| `--model haiku` | `init.model: claude-haiku-5-5`, turn succeeded |
| `--resume <id>` in a new process, same or different cwd | Returned the synthetic fact |
| `rate_limit_event` | Reports five-hour and seven-day utilization; usable for quota UI |

**Findings that change the design:**

1. **Claude Code's default system prompt leaks in even with all settings sources off.** A prompt starting "Remember this fact" triggered the built-in auto-memory instructions; with no tools, the model wrote a fake tool call as plain text and the turn stalled. Passing the app's own `--system-prompt` fixed it. The adapter must always replace the system prompt.
2. **Org-managed plugins still load** (`cc-plugin-*`) under `--setting-sources ""`. They contributed no tools here, but the adapter should log `init.plugins` and refuse turns if `init.tools` or `init.mcp_servers` are non-empty.
3. Two runs sat in `requesting` with no output for over 60 s, and one resume run returned nothing within 120 s; retries succeeded. The adapter needs a first-token timeout that interrupts and marks the turn failed (or unknown delivery once the user message may have been accepted).
4. Interrupt reports `is_error: true` with exit code 1; the adapter must map this to `canceled`, not `failed`.

**Open within 0.3:** (client ID persistence resolved in Phase 4 slice 10) PDF/document blocks; signed-out and quota errors. Probe sessions were deleted from `~/.claude/projects` afterwards.

## Phase 0.4 results — native capture

Probe: Tauri 2 app bundle (`CopilotProbe.app`, 4 MB) linking a Swift static library through `swift-rs`. The Swift package builds with Command Line Tools only. The app is launched with `open -n --env …` so macOS attributes permissions to the app, runs a fixed scenario, writes `results.json` and exits. Captured screen images and audio were deleted after measurement; nobody viewed the screenshots.

| Check | Outcome |
| --- | --- |
| `SCScreenshotManager` full display under pointer | 3456×2234 PNG (native Retina), 0.2–0.7 s |
| Self-exclusion via `SCContentFilter(excludingApplications:)` | Magenta probe window: 477,970 sampled pixels when included, 0 when excluded |
| Screen Recording denied | `SCStreamErrorDomain -3801` "user declined TCCs"; no crash. Granting needs System Settings and a relaunch |
| System audio via Core Audio process tap, own process excluded | Captured an `afplay` fixture with microphone permission `notDetermined`; whisper transcribed the Ukrainian clip exactly. First run (prompt open) lost the opening words |
| Microphone via `AVAudioEngine` | Prompted once; 48 kHz mono, 3.9 s of 4 s requested |
| Global shortcuts (`tauri-plugin-global-shortcut`) | ⌘⇧S, ⌘⇧Space registered. ⌘Space also reported success although Spotlight owns it. A duplicate in-app registration failed with `RegisterEventHotKey failed` |
| Rebuild + ad-hoc re-sign | Screen and microphone permissions both reset to not granted |

**Findings that change the design:**

1. **The in-process Swift library works**, so the separate helper is not needed: one bundle, one permission identity.
2. **Core Audio taps satisfy FR-04 System mode** without Screen Recording or microphone permission.
3. **Ad-hoc signing loses permissions on every build.** Daily use needs a stable signing identity: a self-signed code-signing certificate in the login keychain, or an Apple Development certificate. Decide before Phase 1 ends.
4. **Shortcut conflicts with system shortcuts are not reported** by the OS. FR-02 needs a known-reserved list (Spotlight, input source, screenshot keys) and a test-press confirmation; registration success alone is not evidence.
5. A 9 s tap recording held 7.4 s of frames and the microphone lost ~0.1 s. Both-mode alignment must use buffer host timestamps, not frame counts.

**Open within 0.4:** window behaviors (always-on-top across Spaces and full-screen apps, focus, geometry restore), multi-display and display disconnect, device loss, Both mode, 16 kHz conversion in-app (`AVAudioConverter`), sleep/wake.

## Phase 1 slice 1 — app skeleton (2026-11-27)

`app/` holds the real app: Tauri 2, React 19, strict TypeScript, Vite, Tailwind 4, Zustand, react-markdown (raw HTML disabled by default), pnpm.

- **Typed IPC:** `tauri-specta` 2.0.0-rc.29 / `specta` 2.0.0-rc.28 (pinned with `=`; still pre-release). Rust types are the single source; `cargo test` regenerates `app/src/bindings.ts`. Serde phases are disabled so each type has one TS shape.
- **Persistence:** SQLx 0.9 SQLite with migrations in `src-tauri/migrations`; WAL, foreign keys on. Tables: conversations, messages, turn_attempts, provider_bindings. Database at `~/Library/Application Support/dev.local.aidesktopcopilot/copilot.db`.
- **Turn model:** the user message and a `pending` attempt are written in one transaction before the provider is called; then `streaming`, then `completed`, `canceled` (partial reply kept), or `failed`. On startup, any `pending`/`streaming` attempt becomes `unknownDelivery` and is never replayed; the UI offers an explicit "Send again". One in-flight turn per conversation. Events stream over a Tauri `Channel` keyed by attempt ID, so switching conversations cannot reroute them.
- **Provider:** only the fixture provider exists (`[fail]` in a prompt simulates a failure). Codex comes next.
- **Checks run:** `cargo test` — 7 passed (complete, cancel, failure, busy rejection, crash → unknown delivery, event order, bindings export); `pnpm test` — 3 passed; `pnpm typecheck` clean; `pnpm build`; `pnpm tauri build --debug --bundles app` launches and applies migration 1.
- **Not yet:** window/shortcut behavior (FR-01/02), Codex adapter, regenerate, copy, code highlighting, narrowed Tauri capabilities (currently `core:default`).

## Phase 1 slice 2 — Codex adapter (2026-11-27)

- One long-lived `codex app-server` per app, restarted on next use after it exits. Binary found at `/opt/homebrew/bin/codex` or `/usr/local/bin/codex` (GUI apps do not inherit the shell `PATH`).
- Startup refuses any version not starting with `codex-cli 0.169.`, launches with the Phase 0 `--disable` list and `web_search="disabled"`, reports a signed-out account, and reads `config/read` to disable every configured MCP server per thread.
- Threads: `thread/start` (read-only sandbox, `approvalPolicy: never`, app-owned empty cwd, app developer instructions) on the first turn; the thread ID is stored in `provider_bindings`; later turns `thread/resume` once per process.
- Turns send `clientUserMessageId` = the local user message ID. A dropped connection before the `turn/start` acknowledgement becomes `unknownDelivery`; after it, `failed`. Any MCP startup, hook, or non-message item on the thread interrupts the turn and fails it. Server requests (approvals, tool calls, token refresh) are declined.
- Checks run: 7 contract tests against a scripted fake server; live smoke test created a thread, completed a turn, reconnected in a new process, resumed and recalled the synthetic fact (13 s). The live thread was deleted afterwards.
- Not yet: explicit model selection (threads use the user's configured model), image input, rate-limit display, reconciling `unknownDelivery` turns via `thread/read` + `clientUserMessageId`.

## Phase 1 slice 3 — shortcuts and window state (2026-11-27)

- Global shortcuts ⌘⇧H (toggles screen-sharing exclusion, handled natively and persisted in a `settings` row), ⌘⇧N (new conversation) and ⌘⇧X (cancel the current turn) via `tauri-plugin-global-shortcut`; actions reach the UI as a typed `shortcutTriggered` event. Registration failures are kept and shown in the UI on launch.
- Window size and position persist via `tauri-plugin-window-state`. Clicking the Dock icon always brings the window to the front.
- **Pending check:** whether macOS 26.4 capture through ScreenCaptureKit respects `sharingType = .none`. The probe app supports it (`PROBE_PROTECT`, `PROBE_NO_WINDOW`, `PROBE_HOLD_SECONDS`): run one protected copy and capture from a second. Deferred to the final test pass because each probe rebuild resets its Screen Recording grant.
- Not yet: configurable bindings with conflict checks against reserved system shortcuts, always-on-top toggle, theme, focus behavior, restoring onto a visible display after a monitor is removed, ⌘⇧S/⌘⇧Space (they belong to capture and recording in Phase 2).

## Phase 1 slice 4 — session picker and models (2026-11-27)

- "Continue a Codex session…" lists `thread/list` results (excluding the app's own threads, identified by its workspace cwd) and imports one as a conversation already bound to that thread; the next turn resumes it. Earlier history stays with Codex and is not copied locally.
- New conversations can pick a model from `model/list` (hidden models filtered) or keep the provider default; the choice is stored per conversation and passed to `thread/start`/`turn/start`.
- Checks run: `cargo test` 17 passed (fake-server listing/model tests, import binding test); live `live_codex_lists_sessions_and_models` saw 10 models (default `gpt-6.2-sol`) and 50 sessions; `pnpm typecheck`, `pnpm test`, `pnpm build`.
- Not yet: showing the provider's earlier history for an imported session (`thread/read`), refreshing external activity (FR-08 P1).

## Phase 2 slice 1 — screenshots in chat (2026-11-27)

- Swift package `app/src-tauri/swift` (linked via `swift-rs`) captures the display under the pointer with ScreenCaptureKit, excluding the app's own windows, as a PNG in `~/Library/Application Support/dev.local.aidesktopcopilot/attachments/`. Missing Screen Recording permission returns a recovery message and sends nothing.
- ⌘⇧S or the 📷 button pins the open conversation (creating one if needed), captures, then either submits with the suggested prompt (setting "Send screenshots right away", default on, with a disclosure line) or leaves the image as a draft in the composer.
- `attachments` table (migration 4): drafts have no `message_id`; `begin_turn` links them to the user message in the same transaction and rejects reuse. Thumbnails render through Tauri's asset protocol, scoped to the attachments folder.
- Codex receives `localImage` items. Before sending, the adapter checks `model/list` `inputModalities` for the chosen or default model and refuses text-only models with nothing sent.
- Settings saved by an older version get defaults for new fields.
- Checks run: `cargo test` 20 passed; live `live_codex_reads_a_screenshot` read `ZEBRA-4417` (thread deleted afterwards); `pnpm typecheck`, `pnpm test`, `pnpm build`; debug bundle builds with the Swift library and applies migration 4.
- Not yet: capture verified through the app by hand (needs Screen Recording granted to the app; ad-hoc builds lose it on rebuild), display picker, retry for image messages, orphaned draft cleanup.

## Phase 2 slice 2 — audio and transcription (2026-11-27)

- Swift recorder (`Audio.swift`): System audio through a Core Audio process tap that excludes the app's own process, or Microphone through `AVAudioEngine` (permission requested only for this mode). Raw audio is written in the source format and converted on stop to 16 kHz mono 16-bit WAV with `AVAudioConverter`; the raw file is deleted.
- Rust (`recording.rs`): one recording at a time, pinned to the conversation open when it started. ⌘⇧Space or 🎙 starts/stops; ⌘⇧X discards while recording (otherwise cancels the reply). Auto-stop after `recordingCapSeconds` (default 300). A peak below 0.01 counts as silence and is never transcribed, because whisper invents words for silence. The WAV is deleted after transcription, and the audio folder is emptied at startup to clean up after crashes.
- Transcription (`speech.rs`): `whisper-cli` from Homebrew with `ggml-base.bin` in the app's `models` folder; language Auto/English/Ukrainian/Polish. The model is downloaded only on request, through `/usr/bin/curl`, and kept only if size and SHA-256 match. (For this Mac the verified Phase 0 copy was placed there.)
- Outcomes arrive as one typed `recordingEvent`: transcript (sent right away by default, or placed in the composer when "Send transcripts right away" is off), silent, failed, or canceled — the last three send nothing and say so.
- Checks run: `cargo test` 21 passed; live `transcribes_ukrainian_fixture_offline` passed; checksum rejection test; `pnpm typecheck`, `pnpm test`, `pnpm build`; the debug bundle includes both usage descriptions and launches.
- Not yet: recording through the app by hand (needs System Audio and Microphone grants), Both mode (P1), transcript source/duration metadata on the message, transcription progress percentage, `whisper-rs` in-process instead of the Homebrew CLI.

## Phase 3 slice 1 — Claude adapter (2026-11-27)

- `provider/claude.rs` spawns the unmodified `claude -p` (found in `~/.local/bin`, `/opt/homebrew/bin` or `/usr/local/bin`) once per turn with the Phase 0 lockdown: `--tools "" --strict-mcp-config --setting-sources "" --disable-slash-commands --permission-mode default` and the app's own `--system-prompt`. The app never touches credentials.
- The first turn passes a client-generated `--session-id`; later turns `--resume` it. Images go as base64 blocks. Models are the CLI aliases opus/sonnet/haiku, or the user's default.
- Guards: an `init` event listing any tool or MCP server stops the turn before anything is sent; a `tool_use` block stops it; exit before `init` is `failed`, after `init` without a result is `unknownDelivery`; interrupt maps to `canceled`.
- Checks run: 5 contract tests against a shell-script stand-in (flags, resume, tool guard, exit cases, interrupt); live `live_claude_new_session_then_resume` recalled the synthetic word with Haiku (session files deleted afterwards). `cargo test` 26 passed; `pnpm typecheck`, `pnpm build`.
- Known limitation: if a conversation's first Claude turn fails before Claude saves the session, later turns try `--resume` on an ID Claude never stored and fail; start a new conversation. No picker for existing Claude sessions (their files are Claude's internal format).

## Phase 3 slice 2 — read-only project context (2026-11-27)

- Projects are approved through the native folder picker (`tauri-plugin-dialog`, the only dialog permission granted is `dialog:allow-open`), canonicalized and stored (migration 5). Each conversation can pick one project or none.
- `context.rs` walks the root with the `ignore` crate: honors `.gitignore`, skips hidden files and `.git`, never follows symlinks and drops any path that resolves outside the root, skips `node_modules`/`target`/`dist`/`build`/`.next`/`vendor`/`.venv`, `.env*`, private-key names and `pem`/`key`/`p12`/`pfx`/`keystore`/`lock` files, and files over 256 KB. It scores files by question terms, takes up to 5 files and 3 merged line ranges each, within 12,000 characters. `AGENTS.md` and `CLAUDE.md` at the root are always included.
- The excerpts are wrapped as quoted reference data that cannot change instructions. The stored user message keeps only what the user typed; each attempt records `contextReferences` (path and line range), shown under the message as "Sent context".
- Checks run: `cargo test` 30 passed, including fixture tests that a fake `.env` secret, a `.pem`, a git-ignored file, `node_modules` and a symlink escape never reach the context, that retrieval leaves files unchanged, and that a project turn records its references while storing only the typed text.
- Not yet: Git metadata, FTS5 index, per-project extra exclusions, document attachments and profiles (FR-10).

## Phase 4 slice 1 — local deletion and cleanup (2026-11-27)

- Each conversation row has a delete action with an inline confirmation that says the provider keeps its own session copy. Deletion is refused while a reply is streaming, removes the conversation and everything cascading from it (messages, attempts, bindings, attachments), then deletes only those attachment files that resolve inside the app's `attachments` folder.
- Unsent draft screenshots can be discarded from the composer.
- At startup, drafts unsent for 24 hours are discarded and any file in `attachments` that no row references is deleted.
- The window capability shrank from `core:default` to `core:event:default` plus `dialog:allow-open`. Tauri exempts channel streaming from the ACL. Runtime confirmation is part of the hand test pass.
- Logs (`eprintln`) carry ids and error text only, never prompts, transcripts or captured content.
- Checks run: `cargo test` 33 passed (deletion refused mid-turn, rows gone, a referenced file outside the app folder survives, orphan sweep keeps recent drafts, stale drafts discarded while sent attachments stay); typecheck and Vitest clean.

## Phase 4 slice 2 — document attachments (2026-11-27)

- 📎 attaches text, Markdown, JSON, YAML, CSV and source files (read as UTF-8) and PDF, DOCX and RTF (extracted locally by PDFKit/AppKit in the Swift library). Extraction runs once at attach time and only the text is stored (migration 6); the original file is never modified or copied, and local deletion never touches it.
- Refused with a stated reason and nothing attached: secret-looking names (same rules as project context), files over 20 MB, non-UTF-8 or binary text, unsupported types, password-protected PDFs, and documents with no text (scanned PDFs; no OCR).
- Documents totalling up to 24,000 characters are sent whole; larger ones send up to 8 excerpts each, ranked by the question, within that budget. They share the quoted `<project-context>` block with project excerpts, and "Sent context" lists each document with its line range. Codex's text-only model check applies to screenshots only.
- Checks run: `cargo test` 39 passed, including native PDF (generated with `cupsfilter`) and DOCX (generated with `textutil`) extraction, each refusal reason, whole-versus-excerpt selection, and a turn whose prompt carries the document text while the stored message keeps only the typed question.
- Not yet: FTS5 index and reusable profiles; PDF page images.

## Phase 4 slice 3 — reusable profiles with FTS5 search (2026-11-27)

- A profile holds a name, standing instructions (including response style), an optional project, an optional preferred provider and model, and a document library (migration 7). Profiles are edited in a panel opened from the sidebar's profile picker; new conversations start with the selected profile and its provider/model, and the conversation header can switch profiles.
- Library documents use the same local extraction and refusals as attachments. Their text is split into 30-line chunks in an SQLite FTS5 table; each turn quotes up to 6 chunks ranked by `bm25` for the question's terms, within the 24,000-character document budget. Terms are quoted, so the user's text cannot form FTS5 query syntax.
- A turn uses the conversation's project, or the profile's project when the conversation has none. Instructions go first in the prompt as the user's own; excerpts stay in the quoted data block and appear under "Sent context".
- Removing a document or deleting a profile drops its index entries (trigger, including the cascade); conversations that used a deleted profile continue without it.
- Checks run: `cargo test` 42 passed. A turn on the Billing profile quotes only the matching chunk (line 91) and the instructions; switching the conversation to Travel quotes only Travel's document; a removed document leaves search, a deleted profile leaves no chunks, and hostile FTS5 syntax is harmless. Typecheck, Vitest and the frontend build are clean.
- Not yet: semantic ranking, PDF page images.

## Phase 4 slice 4 — reconcile unknown delivery (2026-11-27)

- A Codex turn in "delivery unknown" shows **Check with Codex**. The app calls `thread/read` with turns and finds the `userMessage` whose `clientId` equals the local message ID sent as `clientUserMessageId`. Found and completed: the recorded reply is stored and the turn becomes completed. Found but interrupted or failed: the partial reply is stored and the turn is failed. Still running: nothing changes. Not found: the turn is marked failed with "never received", which offers Send again. The app never resends on its own.
- Claude has no client message ID in stream-json (open item from Phase 0.3), so its unknown turns stay manual.
- Checks run: `cargo test` 44 passed, including a fake-server test for all four outcomes and a test that reconciling refuses settled turns and leaves unsupported ones unchanged. The live Codex test now confirms a delivered turn is found by its client ID from a fresh process and an unknown ID is reported as not received; the test thread was deleted afterwards.
- Not yet: showing turns added from the Codex CLI between launches (external activity refresh).

## Phase 4 slice 5 — refresh from the Codex CLI (2026-11-27)

- Codex conversations have **Refresh from Codex**. It reads the thread history and copies each finished turn the app did not send into the conversation, ordered by the turn's start time and labeled "From the Codex CLI". The app's own turns are recognized by their client ID; copied turns carry the provider turn ID under a unique index (migration 8), so repeated refreshes add nothing. Running turns are skipped until they finish. Refresh is refused while a reply is streaming. For an imported session this also shows the earlier CLI history.
- Checks run: `cargo test` 46 passed, including history parsing (text, image placeholder, partial and running turns, start times) and a refresh test where the app's own turn is skipped, the CLI turn is added once, a second refresh adds nothing, and a running turn waits.
- Not yet: warning about concurrent activity while a turn is in flight (best-effort only, since a local lock cannot bind the CLI).

## Phase 4 slice 6 — window options and configurable shortcuts (2026-11-27)

- Settings add **Keep window on top** (`set_always_on_top`) and **Theme** (Match macOS, Light, Dark via `set_theme`; the webview's `prefers-color-scheme` follows the window appearance, so the Tailwind `dark:` styles switch with it). Both persist and apply at startup.
- Shortcuts are editable: click a shortcut, press the new keys, Esc cancels, and Restore defaults resets them. The backend rejects invalid accelerators, ones without Command/Control/Option, system- or app-reserved combinations (⌘Space, ⌃Space, ⌘Tab, ⌘Q/W/H/M/A/C/V/X/Z, ⌘⇧3/4/5, ⌘⌥Esc) and duplicates, and re-registers only when the bindings change. Shortcuts macOS refuses to register are outlined in red with the reason. Settings saved before an action existed get that action's default.
- `tauri-plugin-window-state` restores the saved position only when a connected display contains it, which covers FR-01's "restore on a visible display".
- Checks run: `cargo test` 48 passed (validation reasons, default fallback); Vitest 6 passed (accelerator building, modifier-only presses, macOS symbol display); typecheck clean.

## Phase 4 slice 7 — microphone and system audio together (2026-11-27)

- Hand testing showed recording captured only system audio (the old default), so the user's voice was never recorded. A new source, **Mic + system audio**, is now the default. Each source records to its own raw track (`AVAudioEngine` for the microphone, the Core Audio process tap for system audio). On stop, each track is resampled to 16 kHz mono, the tracks are summed with clipping, and one WAV goes to whisper. The microphone starts first so its permission prompt finishes before system audio flows. If either source fails to start, both stop and their files are deleted.
- The user's saved source was switched from System to Both in their local settings.
- Checks run: `cargo test` 48 passed, typecheck and Vitest clean, and the signed bundle builds and launches. Hand test (2026-11-27, macOS 26.4, signed debug build): **Verified** by the user: a Mic + system audio recording transcribed correctly.

## Phase 4 slice 8 — background opacity and menu bar mode (2026-11-27)

- **Background opacity** (30–100%): the window is transparent (`transparent: true`, which needs `macOSPrivateApi`) and the page background uses a `--window-opacity` alpha, so text and controls stay opaque. The backend clamps the value.
- **Menu bar icon** is always present, with Show, New conversation and Quit. **Menu bar only** hides the Dock icon (`set_dock_visibility`) while the window and shortcuts keep working.
- Checks run: `cargo test` 48 passed, typecheck and Vitest clean, and the signed bundle builds and launches. Not yet verified by hand: the translucent background, the menu bar menu, and hiding the Dock icon.

## Phase 4 slice 9 — speech model choice and vocabulary hints (2026-11-27)

- Settings offer **Base** (default, 148 MB) or **Medium** (1.5 GB, more accurate, slower). Each downloads explicitly and is kept only if its size and SHA-256 match the values published in the Hugging Face LFS pointer (the base values matched the ones verified in Phase 0.5). Verification now streams the file instead of reading it into memory.
- **Names and terms you often say** (up to 400 characters) are passed to whisper as `--prompt`, which biases spelling toward them.
- Checks run: `cargo test` 48 passed; the live Ukrainian fixture still transcribes with a vocabulary hint; typecheck and Vitest clean. Not yet verified: downloading and using the medium model.

## Phase 4 slice 10 — Claude unknown-delivery reconciliation (2026-11-27)

- Probe: a stream-json user message's `uuid` is stored on the matching `user` record of Claude Code's session transcript (`~/.claude/projects/<encoded cwd>/<session>.jsonl`). Assistant records follow it, and the finished reply carries `stop_reason: end_turn`.
- The app now sends each Claude turn with `uuid` = the local message ID. **Check with Claude** reads that transcript (read-only; the app never writes it) and applies the same outcomes as Codex: received and finished, received but unfinished, or never received. The transcript format is undocumented, so a missing file reports "cannot look the message up" instead of guessing.
- Checks run: `cargo test` 49 passed, including transcript parsing. The live Claude test confirms a real turn is found by its client uuid and an unknown uuid reads as never received; its session folder was deleted afterwards.

## Phase 4 slice 11 — external activity warning (2026-11-27)

- Codex's thread `status` reflects only this app's own server process, so it cannot see a CLI elsewhere. Before each Codex send the app reads the thread history instead. A turn it neither sent (by client ID) nor imported is outside activity. If one is still running, the message is held with "Codex is answering in another client" (Send anyway / Wait). If finished turns were added, it is held with Refresh first / Send anyway / Cancel. Nothing is sent until the user chooses. If the check itself fails, the send goes ahead and reports the real error. This is best effort; a local check cannot lock out another client.
- Fork is not offered: the app has no fork flow yet.
- Checks run: `cargo test` 50 passed (unseen turns include running ones and drop after import); typecheck, Vitest and the signed bundle are clean.

## Phase 4 slice 12 — pinned overlay and slim layout (2026-11-27)

- **Pin window** (formerly Keep window on top) now does more than raise the level. Through the Swift library it sets the NSWindow to the floating level and adds `canJoinAllSpaces` and `fullScreenAuxiliary`, so the window follows the user across Spaces and can sit beside full-screen apps. It stays visible when another app is focused. Changes run on the main thread. Turned on in the user's settings at their request.
- The sidebar collapses (☰, remembered per machine) and the minimum window size is now 340×280, so the window can be a slim chat strip. ⚙ stays reachable while the sidebar is hidden.
- Checks run: typecheck and Vitest clean; the signed bundle builds; `CGWindowList` reports the window at layer 3 (floating). Not yet verified by hand: following across Spaces and over a full-screen app. Hand test: floats over other apps (Verified); did not follow to other Spaces. The window server listed one regular desktop and three full-screen app spaces. Pinning now also switches the app to an accessory (UI element) app and back, as Electron's `setVisibleOnAllWorkspaces` does, because macOS admits a regular app's window into full-screen spaces only after that. The Dock icon is kept unless Menu bar only is on. Awaiting a re-test.

## Phase 4 slice 13 — overlay styling (2026-11-27)

- Restyled toward the user's reference: a frameless window (`titleBarStyle: Overlay`, hidden title) on a blurred `hudWindow` material with a tinted background, a compact top bar (sidebar toggle, conversation switcher with New, provider · model, a recording-source pill that cycles Mic + system / System / Mic, settings), large unboxed answers with small user pills, and a rounded input bar with a round mic button (pulsing red while recording), screenshot, attach, and a round send/stop button. Enter sends and Shift+Enter adds a line. Typing with no conversation open creates one.
- Empty toolbar areas drag the window, which adds the `core:window:allow-start-dragging` permission.
- Checks run: typecheck, Vitest, and the signed bundle are clean. Not yet verified by hand: the look, dragging, and the traffic lights not overlapping controls.

## Phase 4 slice 14 — UI polish and component kit (2026-11-27)

- `App.tsx` was split into `Toolbar`, `Sidebar`, `Chat`, `Composer`, `Settings` and `Profiles`, sharing a small kit in `ui.tsx`: `IconButton`, `Pill`, `Select`, `Switch`, `Card`/`Row` (System Settings–style groups), `Kbd`, `Banner` and `TextAction`. Icons come from `lucide-react`, which replaces the emoji.
- Chat: a titled toolbar with a provider badge, unboxed Markdown answers with styled code and a hover Copy button, gradient user pills, typing dots while waiting, and a streaming caret. An empty state lists the shortcuts. The composer is a floating glass bar with gradient mic and send buttons, an auto-growing input, and an inline recording strip showing source, timer, a level meter, and Discard/Done. Errors and warnings are rounded banners.
- Settings and Profiles use grouped cards with switches; the Profiles page opens on the first profile.
- Design preview: `pnpm design` (or `vite build --mode mock`) renders the UI in a browser against a mocked IPC (`src/dev/mock-ipc.ts`, sample data, `?view=` and `?state=` for empty, recording, transcribing, streaming and error). It is excluded from the app bundle. Headless Chrome screenshots of chat, sidebar, settings, profiles, empty, recording and light mode were reviewed.
- Checks run: typecheck and Vitest clean; the signed bundle builds and launches.

## Fix — duplicate Dock icons (2026-11-27)

- The user saw several AI Desktop Copilot icons in the Dock from one process. Tao documents the cause: quick Dock hide/show cycles make macOS leave duplicate icons. Every settings save (the opacity slider saves on each step) re-ran Tauri's Dock-visibility call and the pinning accessory switch, and at startup a show was followed immediately by the pin's hide.
- Now Dock visibility changes only at launch in menu-bar-only mode or when that setting changes. The pinning switch runs once per pinning, and the icon returns a full second later.
- Checks run: `cargo test` 50 passed; after relaunch `lsappinfo` lists one registration. Not yet verified by hand: one Dock icon after using the settings.

- Follow-up the same day: duplicates still appeared, because even a single accessory→regular switch can leave a ghost tile that persists until the Dock restarts. Pinning no longer touches the activation policy at all. It sets the floating level plus `canJoinAllSpaces` and `fullScreenAuxiliary`. Floating over full-screen apps is offered through Menu bar only, a permanent accessory app with no switching. The Dock was restarted once to clear the accumulated ghosts.

## Release 0.1.0 (2026-11-27)

- Release build (`pnpm tauri build`, 8.7 MB, signed with the local identity, hardened runtime) installed at `/Applications/AI Desktop Copilot.app`. The designated requirement matches the debug builds, so existing permissions and app data carry over. Launched from /Applications with migrations 1–8 applied. Tagged `v0.1.0`.
- README rewritten from the starter text to describe the app, its requirements, build/install and development.
- Known limits: forking a session is not built; floating over full-screen apps needs Menu bar only; several hand checks in the checklist below are still open.

## Test pass and release 0.1.1 (2026-11-28)

- **Live tests** (real accounts) passed 5/5: Codex text with resume, Codex screenshot, Codex session and model listing, Claude new session with resume and transcript lookup, and offline Ukrainian transcription. The test sessions were deleted.
- **UI end-to-end**: Playwright (`pnpm e2e`, installed Chrome) drives the real frontend against a stateful in-memory backend (`src/dev/mock-ipc.ts`) that streams replies through real Channel callbacks. 27 tests cover: first message, streaming, Enter/Shift+Enter, stop, failure with retry, switching, copy, new/delete/import conversations, sidebar toggle, screenshots (auto and draft), documents and refusals, record/stop/discard, the source pill, settings switches, shortcut re-recording and duplicate refusal, profiles, the CLI-activity warning, the error banner, plus regressions below. The native window itself still needs the hand checklist; this shell has no Accessibility or Screen Recording permission.
- **Independent review** (fresh agent) reported 15 findings. Each was verified, fixed and covered by a test where practical:
  - A Claude conversation whose first turn failed tried `--resume` on a session that never existed. New sessions are now chosen by whether the transcript exists.
  - Retrieval panicked on an empty file whose path matched. `AGENTS.md`/`CLAUDE.md` symlinked outside the project were read. Both fixed with tests.
  - A turn whose finalization failed or panicked never emitted `Finished`, leaving the UI on Stop. A terminal failed event is now always sent.
  - Two quick "Check with…" clicks could store the reply twice. The unknown turn is now claimed atomically.
  - Cancel or stop while the recorder was still starting (mic prompt) orphaned a running recording. Startup is now tracked and honored.
  - Codex deltas were not matched by turn, and a missing turn ID hung the loop. Both fixed.
  - Frontend: per-conversation streaming (one reply no longer blocks or hijacks another), ordered event flush, a double-Enter guard, transcripts that cannot be sent are kept in the input box and appended to the right conversation, settings saves serialized with echo suppression (the slider no longer snaps back), imported Codex sessions copy their history (so the CLI warning does not fire on every send), and ⌘⇧X during transcription no longer stops an unrelated reply.
  - Not changed: the Swift audio callback writes to disk inside its lock. This is a possible dropout risk, not a traced bug.
- Checks: `cargo test` 54 passed; Vitest 6; Playwright 27; typecheck clean; the production bundle contains no mock code. Release 0.1.1 is installed in /Applications and tagged `v0.1.1`.

## Shortcut and speech model review (2026-11-28, macOS 26.4.1)

- FR-02: settings changes reserve new global shortcuts before saving. A refused replacement releases only keys acquired for that change. Existing keys can swap actions, and the active mapping changes after the settings write succeeds. A focused Rust test exercises a swap and a refusal partway through a batch. Native conflict and keypress testing from another app remains open.
- FR-05: Settings offers multilingual tiny, base (default), small and medium. Tiny and small were downloaded to temporary storage, verified against the upstream Git LFS sizes and SHA-256 values, and used with whisper-cli on the synthetic English fixture. Both recovered the time and project name.
- Verification: 55 Rust tests, 6 Vitest tests, 27 Playwright tests with mock IPC, TypeScript typecheck and the separate offline Ukrainian fixture passed. Live provider tests and a signed release rebuild were not run for these changes.

## Native UI retest (2026-11-28, macOS 26.4.1)

- Built the current checkout with the local signing identity and a separate bundle identifier (`local.copilot.ui-test`). In Settings, Tiny displayed 78 MB and Small displayed 488 MB. Small persisted after quitting and relaunching the test app.
- Clicking a shortcut showed “Press keys…” but WKWebView kept focus on the page. The recorder now explicitly focuses its button. Rebuilt and verified through the native UI that clicking the recorder and pressing Control–Option–Shift–J updates the binding. A subsequent bare K produced a validation error and preserved the J binding. The focused Playwright rebinding test passed.
- Open FR-02 finding: a separate Carbon fixture successfully held Command–Shift–H exclusively, yet Restore defaults showed that binding as accepted with no conflict warning. The app’s shortcut dependency registers with nonexclusive flags. A registration success is insufficient evidence that the shortcut can fire. The test fixture was released.
- Pressing the rebound combination through computer control targeted at Calculator did not toggle the test app’s setting. Physical cross-app key delivery remains unverified. Quit the isolated test app after the run.

## Optional Space recording shortcut (2026-11-28)

- Added **Settings → Recording and transcription → Space to record**, initially off, including for existing settings. Plain Space in the focused copilot toggles the same recorder as the global shortcut. Modified keys, key repeats, text entry and focused controls retain their existing behavior.
- Verified with 28 Playwright tests using mock IPC and 55 Rust tests. The production TypeScript and signed macOS builds passed, and the release bundle passed strict signature verification. A live microphone recording with this shortcut was not run.

## Continue Claude Code sessions, release 0.2.0 (2026-12-02)

- "Continue a Claude Code session…" lists sessions created in Claude Code itself, newest first, from its transcripts in `~/.claude/projects`. Each entry shows its custom title or first prompt and its folder. Sessions the app ran in its own workspace are left out. The transcript format is undocumented, so the reader (`provider/claude/transcript.rs`) only reads, tolerates unknown records, and scans the first 400 lines per file for the list.
- Claude Code resumes a session only from the folder it ran in, so a continued session's turns run with that folder as the working directory. The lockdown flags (no tools, MCP, settings or slash commands) still apply. New sessions still run in the app's workspace.
- Claude conversations now get the same per-provider features Codex had: history is copied in when a session is continued, Refresh from Claude Code, the "turns added elsewhere" warning, and Check with Claude, all backed by one transcript parser (typed prompts only; tool results, meta, side-chain and command records are skipped). Labels name the right CLI.
- Checks run: `cargo test` 57 passed (history parsing, listing order, titles, folders, own-session exclusion); Playwright 29 (adds continuing a Claude Code session); a new live test creates a session with the real `claude` CLI in its own folder, then the app lists it, resumes it from a different workspace and recalls its synthetic fact, and finds its own turn in the history by client ID. The test session was deleted. Release 0.2.0 is installed in /Applications.

## Assessment of the requirements

The spec is careful about authorization, data boundaries and delivery semantics, and those parts hold up. Changes proposed (applied to SPEC/PLAN where marked):

1. **Provider lockdown is a P0 requirement, not a default.** Finding 1–3 above. Added to FR-07. *(applied)*
2. **macOS minimum.** Only macOS 26.4 hardware exists; 15.0 cannot be verified. Target the current macOS as minimum for a personal build. *(applied)*
3. **Swift boundary.** Prefer a Swift static library linked into the Tauri binary (`swift-rs`) over a separate helper process: one TCC identity, no extra IPC or signing of a second executable. Keep the helper as the fallback if the probe fails. *(applied to SPEC as the first option to probe)*
4. **System audio.** Probe Core Audio process taps (`AudioHardwareCreateProcessTap`, macOS 14.2+) alongside ScreenCaptureKit audio; taps need only the System Audio Recording permission, not Screen Recording, and can exclude the app's own process.
5. **P0 is large.** Moved to P1: menu-bar mode, opacity slider, bare-Space toggle, Both-mode mixing, vocabulary hints, medium model. Kept P0: screenshot, System or Mic audio, transcription, persistent chat, Codex text/image/resume.
6. **Toolchain:** Rust and pnpm must be installed before Phase 0.4. XCTest requires full Xcode; use Swift Testing/manual matrix otherwise.

## Decisions

| Date | Decision |
| --- | --- |
| 2026-11-27 | Codex uses the shared `~/.codex` home with the per-version lockdown, keeping CLI session resume. |
| 2026-11-27 | ⌘⇧H no longer shows/hides the window. It toggles an opt-in, persisted "Hide from screen sharing" setting (`set_content_protected`, i.e. `NSWindow.sharingType = .none`); the window stays visible to the user, an indicator shows while it is on, and the UI says some capture tools may ignore it. |
| 2026-11-27 | Builds are signed with a self-signed "AI Desktop Copilot Local Signing" identity (login keychain, trusted for code signing only, valid 10 years) and the hardened runtime with the `audio-input` entitlement. The designated requirement is the bundle ID plus the certificate's leaf hash, so macOS permissions survive rebuilds. Signing needs this keychain identity; on another Mac, create one the same way or remove `signingIdentity` from `tauri.conf.json`. |
| 2026-11-27 | Claude uses the personal-use reading: the app spawns the unmodified `claude` binary with the user's own login, never reads or handles credentials, and is not distributed. |

## Open decisions

None.

## Next handoff

Implemented: Phases 1–3 and FR-08 (resume, reconcile, CLI refresh), FR-09, FR-10, FR-11 deletion and cleanup, FR-01 always-on-top and theme, and configurable shortcuts. All roadmap items are implemented except forking a session; what remains is the hand test pass below.

**Hand test pass (Not yet performed).** Builds are signed with the stable local identity, so permissions granted once persist across rebuilds. Earlier ad-hoc permission entries were reset. Check:

1. Shortcuts from another focused app: ⌘⇧S, ⌘⇧Space, ⌘⇧H, ⌘⇧N, ⌘⇧X, and a rebound shortcut.
2. Screen-share exclusion while sharing (and `probes/native` with `PROBE_PROTECT`, `PROBE_NO_WINDOW`, `PROBE_HOLD_SECONDS`).
3. Screenshot capture, permission denial and recovery; system and microphone recording; transcription.
4. Codex and Claude turns, cancel, model choice, session picker, Refresh from Codex after a CLI turn, Check with Codex on an unknown-delivery turn.
5. Project context, document attachments (PDF, DOCX, code), profiles and switching them.
6. Delete a conversation, discard a draft, always on top, theme, relaunch restoring geometry and settings.
7. The narrowed capability (`core:event:default`): streaming replies, settings and recording events all still arrive.

Record each result with date, environment, steps, outcome, evidence and decision. Use **Not yet performed**, **In progress**, **Verified**, **Failed**, or **Blocked**. Keep secrets and captured content out of this file.
