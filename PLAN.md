# Implementation roadmap

Phase 0.1/0.2 probes ran on 2026-11-27; other tasks are **not yet performed**. This is a proposed sequence for the next agent to validate and refine. Feature requirements and acceptance criteria live in [SPEC.md](SPEC.md). Record observed results and decisions in [PROGRESS.md](PROGRESS.md).

## Phase 0 — Technical feasibility

Start with current official documentation and small, independent probes. Use synthetic prompts, images, audio, and disposable provider sessions. Record OS, hardware, versions, commands or reproducible steps, observed results, and limitations. Keep the main app unscaffolded while validating the critical subscription path.

| Task | Evidence required |
| --- | --- |
| 0.1 Codex authorization and protocol | Identify an officially supported embedding and ChatGPT subscription path. On the intended account and version, demonstrate discovery, sign-in state, model selection, text and vision streaming, and cancellation using the version-matched protocol. Exercise process restart and quota/auth handling through a fixture when live errors are impractical. |
| 0.2 Codex session continuity and tools | Resume a synthetic thread created in the CLI and retrieve a unique fact. Determine which discovery, fork, history, and reconciliation operations are supported. Demonstrate that the selected permissions prohibit unintended tool execution and repository writes before enabling the adapter. |
| 0.3 Claude authorization before execution | Check current official integration and subscription terms for this exact use. Only if permitted, run text, streaming, model selection, resume, cancel, permissions, and image/document capability probes. Record available/disabled and why. |
| 0.4 Native capture and window | Install Rust and pnpm. Try a minimal Tauri app with a linked Swift static library on target macOS; compare Core Audio process taps with ScreenCaptureKit audio. Capture full displays with readable output and self-exclusion. Exercise System with mic permission off, Microphone, and Both. Validate permission grant/deny, device/display changes, global shortcut conflicts, window behaviors, and the signed helper's permission identity. |
| 0.5 Offline speech and packaging | Convert sample tracks to mono 16 kHz PCM. Transcribe English, Ukrainian, and Polish offline, measure throughput and cancellation, and verify cleanup. Validate weight acquisition and licensing, arm64 helper packaging, permission descriptions, and local signing needs. |

**Exit:** Record a decision and evidence for every gate, with limitations or blocked items explicitly open. A failed Codex gate needs a product decision on the subscription-first workflow. Claude can remain disabled with a clear reason. Revise platform assumptions if hardware results require it.

## Phase 1 — Core desktop chat

- [x] Scaffold Tauri v2, React, strict TypeScript and Rust with pnpm. Establish typed IPC, fixture provider, and SQLite migrations. (Capability narrowing still open.)
- [ ] Generate Codex protocol types from the pinned version's schema, and add a startup lockdown self-check that blocks turns when it fails.
- [ ] Implement window/settings and shortcut behavior, persistent chat, streaming Markdown, copy, cancel, and explicit recovery.
- [x] Wire the verified Codex text path and saved session resume (app-created threads; CLI session picker still open). Handle process exit, unknown delivery, and subscription state. Keep unsupported capabilities gated.

**Exit:** FR-01, FR-02, and the text paths of FR-06 through FR-08 pass against fixtures and the authorized Codex smoke flow where applicable. Restart preserves history, and cancellation and reconnect do not duplicate turns.

## Phase 2 — Screenshots and audio MVP

- [x] Deliver one action full-display screenshot capture (display picker still open) with display selection, PNG/thumbnail, permission handling, configurable auto submission, and capability-aware delivery.
- [x] Deliver System/Microphone capture (Both in P1), visible recording state, duration cap, and cancellation. Convert locally and wire Whisper with model, language, progress, cleanup, and edit/resend.
- [ ] Run the mixed media chat, permission denial, offline speech, and restart flows on real macOS.

**Exit:** FR-03 through FR-06 pass for applicable P0 inputs. The local release candidate satisfies P0 for Codex, including saved-thread resume.

## Phase 3 — Context, session sync, and Claude

- [ ] Add approved repository roots and search, attachment extraction, FTS5 and reusable profiles. Test path boundaries and outbound context.
- [ ] Add supported discovery, fork, import, refresh and sequential session reconciliation. Handle external activity and uncertain delivery.
- [x] Add Claude when the Phase 0 authorization/capability evidence supports it. Reuse provider contract tests and make unavailable capabilities explicit.

**Exit:** FR-08 sequential refresh and FR-09/10 acceptance criteria pass. Claude has either a verified supported path or a documented disabled state. The two providers have separate bindings.

## Phase 4 — Personal distribution and hardening

- [ ] Complete FR-11 privacy and deletion checks. Exercise fault recovery, permission revocation, retention, sleep/wake, and signed arm64 bundling on the target macOS matrix.
- [ ] Record baseline performance and remaining limitations. Document installation, permissions, local data locations, backups/deletion, and minimum supported provider versions.

**Exit:** The personal build installs and launches on the intended Mac, capture and model flows work with documented permissions, and every applicable acceptance criterion has reproducible evidence.

## Later (P2)

Evaluate region capture, additional response controls, supported local model adapters or MCP, and live session observation only when there is a concrete need and a documented supported interface. Sequential sync remains the supported design target.
