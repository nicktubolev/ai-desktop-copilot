//! Design preview only: replaces the Tauri backend with sample data so the UI renders in a plain browser.
//! Loaded by `vite build --mode mock`; never part of the app bundle. Pick a state with `?view=` and `?state=`.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Conversation, ConversationDetail, Profile, Settings, SpeechStatus } from "../bindings";
import { useChat } from "../chat-store";
import { useRecording } from "../recording-store";
import { useView, type View } from "../view-store";

const params = new URLSearchParams(location.search);
const state = params.get("state");
const now = Date.now();

const conversations: Conversation[] = [
  { id: "c1", title: "JavaScript variables", provider: "codex", model: "gpt-6-luna", projectId: null, profileId: null, createdAt: now - 3_600_000, updatedAt: now - 120_000 },
  { id: "c2", title: "Quicksort complexity", provider: "claude", model: "sonnet", projectId: null, profileId: null, createdAt: now - 86_400_000, updatedAt: now - 7_200_000 },
  { id: "c3", title: "Standup notes", provider: "codex", model: null, projectId: null, profileId: null, createdAt: now - 3 * 86_400_000, updatedAt: now - 2 * 86_400_000 },
];

const answer = `In JavaScript you declare variables with three keywords:

- \`const\` — for bindings you won't reassign (usually the default).
- \`let\` — for bindings you may reassign.
- \`var\` — older syntax; avoid it, since function scope and hoisting can surprise you.

\`\`\`js
const name = "Ada";
let count = 0;
var legacy = true;
\`\`\``;

const message = (id: string, role: "user" | "assistant", content: string, minutesAgo: number) => ({
  id,
  conversationId: "c1",
  role,
  content,
  providerTurnId: null,
  createdAt: now - minutesAgo * 60_000,
});

const detail: ConversationDetail = {
  conversation: conversations[0],
  messages: [
    message("m1", "user", "Quick sort?", 9),
    message("m2", "assistant", "**Quicksort** picks a *pivot*, partitions the other items into smaller and larger, then sorts each side recursively. It averages **O(n log n)** time, with an **O(n²)** worst case.", 8),
    message("m3", "user", "What are the ways to define a variable in JavaScript?", 3),
    message("m4", "assistant", answer, 2),
  ],
  attempts: [
    { id: "a1", conversationId: "c1", userMessageId: "m3", assistantMessageId: "m4", provider: "codex", state: "completed", error: null, contextReferences: [], createdAt: now, updatedAt: now },
  ],
  attachments: [],
};

const settings: Settings = {
  hideFromScreenSharing: state === "hidden",
  autoSubmitScreenshots: true,
  recordingSource: "both",
  transcriptionLanguage: "auto",
  speechModel: "base",
  transcriptionVocabulary: "",
  autoSubmitTranscripts: true,
  recordingCapSeconds: 300,
  alwaysOnTop: true,
  theme: "system",
  windowOpacity: 80,
  menuBarOnly: false,
  shortcuts: [
    { action: "captureScreen", accelerator: "CommandOrControl+Shift+S" },
    { action: "toggleRecording", accelerator: "CommandOrControl+Shift+Space" },
    { action: "toggleScreenShareHiding", accelerator: "CommandOrControl+Shift+H" },
    { action: "newConversation", accelerator: "CommandOrControl+Shift+N" },
    { action: "cancelTurn", accelerator: "CommandOrControl+Shift+X" },
  ],
};

const profiles: Profile[] = [
  { id: "p1", name: "Interview prep", instructions: "Answer in two sentences, then one example.", projectId: null, provider: "codex", model: null, createdAt: now },
];

const speech: SpeechStatus = { whisperInstalled: true, modelInstalled: true, modelDownloadBytes: 147_951_465 };

const responses: Record<string, unknown> = {
  list_conversations: state === "empty" ? [] : conversations,
  get_conversation: detail,
  get_settings: settings,
  list_projects: [{ id: "pr1", name: "orders-api", rootPath: "/Users/me/orders-api", createdAt: now }],
  list_profiles: profiles,
  list_profile_documents: [{ id: "d1", profileId: "p1", path: "/Users/me/notes/system-design.md", createdAt: now }],
  list_models: [{ id: "gpt-6-luna", displayName: "GPT-6 Luna", isDefault: true, acceptsImages: true }],
  speech_status: speech,
  shortcut_status: settings.shortcuts.map(({ action, accelerator }) => ({ action, accelerator, error: null })),
  recording_status: { phase: "idle", source: null, conversationId: null, seconds: 0, level: 0 },
};

mockWindows("main");
mockIPC((command) => responses[command] ?? null, { shouldMockEvents: true });

const view = params.get("view");
if (view === "settings" || view === "profiles" || view === "chat") useView.setState({ view: view satisfies View });
if (params.get("sidebar") === "0") useView.setState({ sidebarOpen: false });
if (params.get("sidebar") === "1") useView.setState({ sidebarOpen: true });

// States that come from live events are set once the app has loaded.
setTimeout(() => {
  if (state === "recording") useRecording.setState({ status: { phase: "recording", source: "both", conversationId: "c1", seconds: 14, level: 0.22 } });
  if (state === "transcribing") useRecording.setState({ status: { phase: "transcribing", source: "both", conversationId: "c1", seconds: 14, level: 0 } });
  if (state === "streaming") useChat.setState({ streaming: { attemptId: "a9", conversationId: "c1", text: "Closures capture the variables of their enclosing scope, so a function" } });
  if (state === "error") useChat.setState({ error: "Codex is not signed in. Run `codex login` in a terminal, then try again." });
}, 300);

// Stands in for the desktop seen through the transparent window.
document.documentElement.style.background =
  "radial-gradient(circle at 20% 20%, #5b7fa6 0, transparent 45%), radial-gradient(circle at 80% 70%, #c9a27a 0, transparent 40%), linear-gradient(135deg, #24384f, #6b8fae 55%, #d8c3a5)";
