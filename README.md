# AI Desktop Copilot

A personal macOS copilot that floats over your work. Ask questions by typing, by capturing the screen, or by recording what you hear. Audio is transcribed on your Mac and only the transcript is sent. Answers come from Codex or Claude Code, signed in with your own accounts.

Version 0.2.0 · macOS 26 · Apple silicon · personal use, not distributed.

## What it does

- **Chat** with Codex (`codex app-server`) or Claude Code (`claude -p`), both locked down to answer-only: no tools, MCP servers, hooks or plugins. You can continue sessions started in the Codex CLI or Claude Code, and turns made there are refreshed in.
- **Screenshots**: ⌘⇧S captures the display under the pointer, leaving this app's window out, and asks about it.
- **Audio**: ⌘⇧Space records the microphone, system audio, or both mixed. Enable **Space to record** in Settings to use Space while the copilot is focused and you are outside a text field or control. whisper.cpp transcribes it offline in English, Ukrainian or Polish, and the audio is then deleted.
- **Context**: read-only project folders (secrets and ignored files are excluded), attached documents (text, code, PDF, DOCX), and reusable profiles with instructions and an FTS5-indexed document library. Every turn lists what it sent.
- **Window**: pin above other apps on every desktop, opacity, light/dark, menu bar mode, opt-in hiding from screen sharing (⌘⇧H), and editable shortcuts.
- **Reliability**: turns are saved before sending, and nothing is resent automatically. "Check with Codex/Claude" asks the provider whether an uncertain message arrived.

## Requirements

- `codex` CLI 0.169.x or 0.171.x, signed in (`codex login`), and/or Claude Code (`claude`), signed in
- whisper.cpp: `brew install whisper-cpp`; the app downloads and verifies its speech model
- To build: Rust (rustup), pnpm, Xcode Command Line Tools

## Build and install

```sh
cd app
pnpm install
pnpm tauri build          # signs with the local identity in tauri.conf.json
ditto "src-tauri/target.noindex/release/bundle/macos/AI Desktop Copilot.app" "/Applications/AI Desktop Copilot.app"
```

Builds are signed with a self-signed "AI Desktop Copilot Local Signing" identity from the login keychain, so macOS permissions survive rebuilds. On another Mac, create an equivalent identity or remove `bundle.macOS.signingIdentity` from `app/src-tauri/tauri.conf.json`. In that case permissions reset with every build.

On first use, grant Screen & System Audio Recording (screenshots and system audio) and Microphone.

## Develop

```sh
cd app
pnpm typecheck && pnpm test           # frontend
pnpm e2e                              # UI end-to-end tests (Playwright + Chrome) against the mocked backend
pnpm design                           # UI in a browser with mocked IPC (?view=settings, ?state=recording …)
cd src-tauri && cargo test            # backend; also regenerates src/bindings.ts
cargo test -- --ignored               # live tests against your real accounts
```

App data lives in `~/Library/Application Support/dev.local.aidesktopcopilot/`.

## Documents

| File | Purpose |
| --- | --- |
| [SPEC.md](SPEC.md) | Product behavior, architecture, acceptance criteria |
| [PLAN.md](PLAN.md) | Phases and release criteria |
| [PROGRESS.md](PROGRESS.md) | What was built and verified, decisions, and the hand-test checklist |
| [AGENTS.md](AGENTS.md) / [CLAUDE.md](CLAUDE.md) | Workflow for coding agents |
