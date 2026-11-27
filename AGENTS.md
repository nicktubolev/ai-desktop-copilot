# AI Desktop Copilot agent guide

1. Read [SPEC.md](SPEC.md) for the product reference and acceptance criteria, [PLAN.md](PLAN.md) for sequencing and feasibility gates, and [PROGRESS.md](PROGRESS.md) for evidence and the next action.
2. Follow the current user's scope. For a review request, validate assumptions and propose changes. For an authorized implementation request, start with the earliest relevant unchecked item in PLAN.md and work in small slices.
3. Record decisions, reproducible checks and remaining work in PROGRESS.md when asked to modify the project. Keep unrun checks explicitly marked.

Use strict TypeScript and pnpm, typed Tauri IPC, a Rust-owned provider boundary, and minimal native macOS code. Keep provider assumptions in the adapter, governed by official auth and feature checks. Refer to FR-07 before adding any provider path, FR-08 before changing session behavior, and FR-09/11 before widening access to files or capture. Use synthetic fixtures for validation and keep credentials out of docs and logs.

Preserve the user's staged and unstaged changes. Change staging only on explicit request. Keep verification focused on the requested work and record which checks actually ran.
