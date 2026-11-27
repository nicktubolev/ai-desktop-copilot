# AI Desktop Copilot project starter

A reference package for a personal macOS copilot with full-display screenshots, selectable system and microphone audio, offline speech transcription, persistent chat, file and repository context, and supported provider session continuation. The proposed app uses Tauri and targets Codex first with Claude Code conditional on official authorization.

Application code and feasibility results are pending. This starter contains Markdown documentation.

| File | Purpose |
| --- | --- |
| [SPEC.md](SPEC.md) | Product behavior, architecture, capability caveats, acceptance criteria, and test strategy |
| [AGENTS.md](AGENTS.md) | Codex entry point and shared engineering workflow |
| [CLAUDE.md](CLAUDE.md) | Claude Code entry point |
| [PLAN.md](PLAN.md) | Feasibility gates, implementation phases, and release criteria |
| [PROGRESS.md](PROGRESS.md) | Initial status, open decisions, and handoff |

## Open in Codex or Claude Code

1. Extract the ZIP into a dedicated folder and open a terminal in that folder. Alternatively, open the folder directly in Codex desktop.
2. Optionally run `git init` for a new project.
3. With your preferred CLI installed, run one of the following from the folder.

```sh
codex
```

```sh
claude
```

Paste this for a review first:

> Read AGENTS.md or CLAUDE.md, then SPEC.md, PLAN.md, and PROGRESS.md. Treat these as project references. Review the requirements and identify assumptions, missing decisions, and what Phase 0 needs to verify. Leave implementation and unperformed checks pending.

When ready to authorize feasibility probes, ask the agent to start PLAN.md Phase 0, use synthetic inputs, and write observed results and unresolved issues to PROGRESS.md. Keep both agent entry files and the shared progress file in the project root.
