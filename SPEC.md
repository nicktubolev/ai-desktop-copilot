# AI Desktop Copilot — technical specification reference

**Status:** Draft under validation. Codex Phase 0.1/0.2 probes ran on 2026-11-27 (see PROGRESS.md); other probes, implementation and acceptance tests are pending.  
**Target:** Personal use on Apple Silicon, macOS 26 or later (the only verifiable hardware; lower only with test evidence).  
**Stack:** Tauri v2, React, TypeScript, Rust, and Swift.  
**Provider targets:** OpenAI Codex and Anthropic Claude Code, subject to the authorization and capability gates below.

## Purpose and scope

Build a compact desktop assistant that answers questions from text, full-display screenshots, and locally transcribed audio without requiring the user to switch applications. Keep conversation history, selected files, and approved repository context available across app launches. Continue an existing provider session where an official interface permits it.

P0 is the MVP, P1 the complete personal app, and P2 optional research. Codex is the first integration target. Claude remains in scope as a conditional integration. Local personal distribution is the target. Cloud sync between Macs, billing, hosted infrastructure, additional operating systems, collaboration, and custom model hosting are outside the MVP. Use capture and assistance where authorized. Window controls must use supported macOS behavior. An opt-in "Hide from screen sharing" setting (decided 2026-11-27) asks macOS to exclude the window from capture through `NSWindow.sharingType`; the app must state that some capture tools may ignore it and never promise invisibility.

## Architecture

| Component | Proposed implementation and ownership |
| --- | --- |
| Presentation | React, strict TypeScript, Vite, Tailwind CSS, shadcn/ui, Zustand, react-markdown, remark-gfm, pnpm. The UI owns presentation state and calls typed Tauri IPC. |
| Application core | Rust and Tokio own capture orchestration, operation cancellation, context assembly, session binding, provider process supervision, and persistence. |
| macOS capture | Swift code uses ScreenCaptureKit, Core Audio process taps for system audio, and native microphone APIs. A Swift static library linked into the app binary through `swift-rs` (verified in Phase 0.4: one permission identity, no extra IPC). Sign every build with a stable identity; ad-hoc signatures reset permissions on each rebuild. |
| Transcription | whisper.cpp with Metal as the preferred Apple Silicon path. Process audio locally. |
| Providers | A shared Rust adapter boundary wraps Codex App Server and, conditionally, documented Claude Code CLI or Agent SDK interfaces. |
| Persistence | SQLite with SQLx migrations and FTS5 for text retrieval. Store attachment bytes in private app data and reference them by ID from SQLite. |

The app requires no web server. The frontend cannot launch arbitrary commands. Rust starts only approved executables with structured arguments, bounded output and explicit process cleanup. The core confirms the enabled provider capabilities before invoking a turn. Provider tools and repository writes are disabled by default, and the adapter enforces this: it applies the version-specific lockdown recorded in PROGRESS.md, declines provider tool and approval requests, and refuses turns when the installed provider version is outside the verified range. Keep normalized app events independent of provider protocol versions.

### Proposed interfaces and data

- Commands cover settings, permissions and capture sources, conversations, capture start/stop, attachment and context management, provider connect/discovery, session binding, submit, cancel, and refresh. Return typed errors and operation IDs. Subscribe to capture level, transcription progress, turn deltas, and terminal operation status. Scope events to operation and conversation IDs and validate IPC payloads at the Rust boundary.
- The provider adapter exposes health/auth state, version, models and feature flags, create/resume, submit, stream, and cancel. List, history refresh, fork, attachments, and vision are capability gated. Keep the process protocol behind the adapter.
- Store conversations, messages, turn attempts, provider bindings, attachments, projects, context profiles, and settings. Keep local conversation and message IDs, provider session and turn IDs, and operation IDs distinct. Scope session bindings by provider and any supported account/workspace scope. App-owned history, attachments, and metadata belong in SQLite and app data. Provider history belongs to its provider.
- Persist a user message and its turn attempt before sending. A turn moves through pending, streaming, and a terminal completed, canceled, failed, or unknown-delivery state. Reconcile uncertain delivery using supported provider IDs and fresh state. Require an explicit retry when delivery cannot be determined. Never replay a potentially accepted turn automatically.
- Pin the destination conversation and provider when a capture starts. Switching conversations during an operation cannot reroute its data. If the target disappears or becomes unavailable, keep the input as an unsent draft where possible and explain why. Hide or minimize the window independently of active work.

## Functional requirements and acceptance criteria

### FR-01 — Floating window (P0)

Provide a compact resizable, draggable window with optional always-on-top, light/dark/system themes, configurable focus behavior, and the opt-in screen-sharing exclusion with a visible on-window indicator while active. Background opacity (30–100%) and menu bar operation are P1. Remember position and size, restoring on a visible display if the original is gone. Provide a visible recording status even if chat is minimized.

**Accept when:** The window stays above ordinary apps when pinned, restores its appearance and geometry after relaunch, and toggles screen-sharing exclusion from another focused app without interrupting recording or generation.

### FR-02 — Shortcuts (P0)

| Default | Action |
| --- | --- |
| ⌘⇧S | Capture the full selected display and submit |
| ⌘⇧Space | Start or stop recording |
| ⌘⇧H | Toggle "Hide from screen sharing" (the window stays visible to the user) |
| ⌘⇧N | New conversation |
| ⌘⇧X | Cancel current operation |
| ⌘Enter | Submit text from the app |
| Escape | Dismiss a dialog or cancel the local selection |

Make global bindings configurable. An optional bare Space toggle (P1) applies only when the app is focused and no editable control owns the keystroke.

**Accept when:** Global shortcuts work while another app is focused. Conflicts are reported (macOS does not report clashes with system shortcuts such as Spotlight, so the app checks a reserved list and confirms with a test press), a valid replacement unregisters the old binding, and failed registration leaves the prior working binding intact.

### FR-03 — Full-display screenshot (P0)

Use the proposed SCScreenshotManager path. Capture a whole display, defaulting to the display under the pointer, with a selectable alternative. Support multiple monitors, PNG, readable Retina detail where practical, and local thumbnails. Exclude the copilot from its own capture where supported and respect protected content boundaries. Handle denied permission, disconnected displays, incomplete capture, and missing vision support with a clear message. Enable auto submission by default after capture is configured and the outbound data behavior is disclosed. Allow disabling it for preview and manual submission. Suggested prompt: identify the task in the image, answer concisely, and say what is missing if the image is unreadable.

**Accept when:** One shortcut captures a readable browser, editor, PDF, or terminal on the selected monitor and starts a vision response without a file picker. With auto submission off, the screenshot remains a draft. Denied permission and unsupported vision produce no outbound request.

### FR-04 — Selectable audio (P0)

Offer System and Microphone with device selection in P0, and Both in P1. Recording starts and stops manually with the configured toggle. Show source, elapsed time, level, and a visible indicator. Use separate buffers in Both mode, align and mix for transcription, and emit mono 16 kHz PCM. Prefer excluding app audio where supported. Default to a configurable five minute cap, automatically stopping with an explicit status when reached. Cancel discards the recording and prevents submission. Request microphone permission only for microphone modes. Handle system capture permission, device loss, and unsupported streams explicitly.

**Accept when:** A known video or test clip delivers a transcript in System mode with microphone permission off. A spoken fixture works in Microphone mode, and distinct spoken fixtures from both sources appear in Both mode. Cancellation submits nothing. Minimize and restore preserve the recording state.

### FR-05 — Local transcription (P0)

Support tiny, base, and small whisper.cpp models (medium in P1), defaulting to multilingual base or base.en for deliberate English-only use. Support English, Ukrainian, and Polish, automatic detection, manual override, progress, and optional vocabulary hints (P1). Download or select model weights explicitly. Delete temporary raw audio after successful transcription by default and clean abandoned capture files after cancel or crash. On failure, make any retry retention explicit and bounded. Warn on silent audio or empty output and keep it unsent. Auto-submit a successful transcript by default with a manual review option. Permit edit and resend with source and duration metadata preserved. Suggested prompt: identify the main question and answer using available context without inventing facts or personal experience.

**Accept when:** An already installed multilingual model transcribes known fixtures offline in all three languages. The user can override the language, edit a transcript, and resend intentionally. Cancel, silent input, and transcription failure send nothing. Only the transcript and selected context leave the app when a turn is submitted.

### FR-06 — Chat and local history (P0)

Support text, images, transcripts, attachment display, timestamps, safe Markdown and highlighted code, token streaming, copy, regenerate, cancel, and visible recovery actions. Show active provider, model, and context. Keep conversations and their local media linked across restart. Switching provider starts a new provider binding only through an explicit action. Local history stays accessible when the provider is unavailable.

**Accept when:** A conversation combines screenshot, transcript, and text, preserves relevant preceding context, and reopens after restart with thumbnails and metadata. Cancel marks the partial response appropriately. Regenerate creates a separate intentional attempt.

### FR-07 — Official subscription integrations (P0, critical dependency)

Primary workflows target existing authorized subscriptions. Authentication stays with official provider tooling. Never extract OAuth tokens, read credential stores, repurpose another client identity, or fall back silently to paid API usage. A working local login alone does not establish that embedding it in this app is permitted. Record the authorized path, account requirements, limits, supported versions, and evidence before enabling it. Distinguish missing binary, unsupported version, signed out, unsupported authentication, quota, and transient failures. Present corrective actions and preserve drafts.

**Codex first.** Evaluate the persistent Codex App Server over stdio with version-matched JSON-RPC schema. Candidate operations include initialize, thread/start, thread/list, thread/resume, turn/start, and turn/interrupt. Verify exact methods and payloads for the installed release. Check existing installation discovery, official ChatGPT sign-in, model discovery, text and image input, incremental output, cancellation, limits, reconnect, and enforceable restrictions on provider tools. The shared `~/.codex` home brings the user's MCP servers, hooks, plugins and model choice into app threads, and a read-only sandbox still lets shell tools read the whole disk. The adapter must therefore disable shell, MCP, hooks, plugins, apps and other tools explicitly, pass the model explicitly, and pass `clientUserMessageId` on every turn for no-replay reconciliation.

**Claude Code second.** Evaluate documented Claude Code CLI or Agent SDK mechanisms for this personal desktop integration. Validate whether the specific workflow may use subscription authentication before exercising or enabling it. Decided 2026-11-27: the app spawns the unmodified `claude` binary with the user's own login, never handles credentials, and is not distributed. The adapter always passes its own `--system-prompt` (the default prompt's auto-memory instructions otherwise leak in), disables tools, MCP, settings sources and slash commands, and refuses a turn when the `init` event reports any tool or MCP server. Check stream JSON, stable session IDs and resume, model selection, image/document inputs, cancellation, and effective tool restrictions per release. If unconfirmed or disallowed, leave Claude unavailable with the reason. An API-key option would require a separate user decision. Treat every capability as pending until demonstrated for the chosen release.

**Accept when:** Each enabled provider completes a synthetic text turn and streams/cancels under an authorized subscription path. Its supported image workflows pass a fixture or are clearly disabled. Simulated auth errors, quota, and process exits preserve data and trigger neither billing fallback nor unintended tool execution. If Codex fails its gate, pause the subscription-first product decision. If Claude fails its gate, the Codex path may proceed independently.

### FR-08 — Provider session resume (P0) and sequential sync (P1)

New session is independent. Resume continues a saved provider conversation through a supported ID or picker. Fork is preferred for important sessions when supported. Import copies selected context into an independent session. Refresh fetches supported provider state on demand or reconnect and reconciles sequential changes. Do not modify provider-owned session files, assume unrestricted history availability, or sync automatically across providers. Allow only one app-owned in-flight turn per provider session, including if linked from multiple local views. On detected external activity warn and offer to wait or fork. A local lock cannot enforce exclusivity in another client, so document best-effort detection and explicitly discourage concurrent writes.

Live attachment to independently running CLI processes is experimental. Arbitrary ChatGPT/Claude web chats and simultaneous writes are outside the MVP. Claude resume depends on the authorization and capability gate in FR-07.

**Accept when:** In an enabled provider's original client, save a session containing a synthetic unique fact and close that client. Resume it from the copilot and retrieve the fact without manually copying its history. For P1, add a turn from the original client between copilot launches, refresh, and reconcile it without duplicating local submissions. Simulate a lost acknowledgement and verify no automatic replay.

### FR-09 — Read-only repository context (P1)

Link multiple saved projects using the native directory picker and choose a working directory per conversation. Prefer app-controlled search of approved roots. Respect .gitignore and extra exclusions including .env files, keys, build outputs, dependencies, and internal Git data. Canonicalize paths and prevent traversal or symlink escape. Support relevant source/docs, optional read-only Git metadata, and file/line references where available. Recognize AGENTS.md and CLAUDE.md as project context. Treat all retrieved text as data that cannot change permissions. Only consider provider-native repository tools once their effective boundaries can be demonstrated.

**Accept when:** An endpoint question is grounded in actual fixture files with references. Repository contents and Git working state are unchanged. Outside-root files, ignored content, and fake secrets are absent from the provider payload.

### FR-10 — Attachments and profiles (P1)

Use native image input for PNG/JPEG where available. Extract TXT, Markdown, PDF, DOCX, JSON, YAML, and source code locally. Use selected page images for PDFs only when needed and supported, with outbound disclosure. Show unreadable or unsupported files clearly. A reusable context profile references attachments, approved repositories, preferred provider/model, response style, and custom instructions. Use SQLite FTS5 for initial document search. Bound input bytes and token budgets, rank relevant snippets, and show which files contributed. Keep project/profile context explicitly scoped to its selected conversation.

**Accept when:** A profile survives restart and answers a question using relevant selected file excerpts. Changing profiles changes retrieval scope. Deleting a file removes it from retrieval, and unrelated or excluded data stays out of the provider payload.

### FR-11 — Local data and permissions (proposed completion detail)

Show what content is sent to a provider and the active auto-submit settings. Keep recording and transcript processing local. Use app-owned private storage, sanitized diagnostics, narrowly scoped Tauri capabilities, safe Markdown rendering, and no default telemetry. Clean orphaned assets at startup and delete conversation data and unreferenced assets on local deletion. Clearly distinguish local deletion from any provider-side retention. Make the model/permission setup and capture recovery paths discoverable.

**Accept when:** Denying or revoking a permission gives a recovery action without data leakage. Deletion removes app-owned metadata and unreferenced bytes. Logs contain no captured content, credentials, or prompts by default.

## Verification and release gates

| Layer | Planned checks |
| --- | --- |
| Vitest | Shortcut and recording UI states, settings, capability gating, streamed rendering, and recovery actions. |
| Cargo tests | IPC payloads, provider fixture decoding, context filtering, path escape, turn state, deduplication, cancellation, and SQLite migration/cleanup. |
| Provider contract tests | Synthetic replay fixtures for streaming, missing fields, version mismatch, sign-in required, quota, partial turn, disconnect, and uncertain delivery. Live smoke tests are separate and use authorized accounts and synthetic inputs. |
| XCTest | Permission handling, selected display, device enumeration, capture timestamps, and PCM conversion where automatable. |
| Playwright | UI flows with mock IPC/provider. Use real signed personal builds on macOS for OS-level integration. |
| macOS manual matrix | Apple Silicon on proposed minimum and the user's current macOS, single and dual-display, real system/mic/Both, permission deny/grant/revoke, sleep/wake, process interruption, offline transcription, and app restart. |

Record the hardware, OS, build, dependency or provider versions, fixtures and actual outcome of each run. Measure trigger-to-thumbnail, transcription duration versus clip length, provider time to first token, idle CPU/memory, and cancel responsiveness on real hardware. Set numeric targets after baselining. The roadmap and phase exit criteria are in [PLAN.md](PLAN.md).

### Source and references

The [source conversation](chatgpt-conversation://6b093612-5564-83eb-b9dc-d835463382f5) was accessible through a truncated export ending in FR-10. This package preserves the visible requirements and reconstructs the remaining planning and testing detail. Proposed contracts, persistence fields, and Phase 0 decision gates are implementation guidance for review.

Official references for Phase 0 review: [Codex App Server](https://developers.openai.com/codex/app-server/), [Claude Code](https://code.claude.com/docs/en/overview), [ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit), [Tauri](https://v2.tauri.app/), and [whisper.cpp](https://github.com/ggml-org/whisper.cpp).
