//! Design preview and UI tests only: an in-memory stand-in for the Rust backend, so the real UI runs in a plain
//! browser. Loaded by `vite --mode mock`; never part of the app bundle. `?view=` and `?state=` pick a starting
//! state; tests drive it further through `window.__mock`.
import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import type {
  Attachment,
  Conversation,
  ExternalActivity,
  Message,
  Profile,
  ProfileDocument,
  Project,
  RecordingEvent,
  RecordingSource,
  RecordingStatus,
  Settings,
  SubmittedTurn,
  TurnAttempt,
  TurnEvent,
} from "../bindings";
import { MIN_WINDOW_OPACITY } from "../bindings";
import { useChat } from "../chat-store";
import { useView } from "../view-store";

const params = new URLSearchParams(location.search);
const state = params.get("state");
const now = Date.now();
let sequence = 0;
const id = (prefix: string) => `${prefix}-${++sequence}`;

/** Reply text for a prompt; a prompt containing "[fail]" fails like a provider error. */
const FAIL_MARKER = "[fail]";
const STREAM_STEP_MS = 40;

type Db = {
  conversations: Conversation[];
  messages: Message[];
  attempts: TurnAttempt[];
  attachments: (Attachment & { text?: string })[];
  projects: Project[];
  profiles: Profile[];
  documents: ProfileDocument[];
  settings: Settings;
  recording: RecordingStatus;
  /** Activity the next Codex send will report, set by tests. */
  external: ExternalActivity;
  /** Paths the next dialog returns, set by tests. */
  dialog: string[] | string | null;
  active: Map<string, () => void>;
};

const defaultSettings: Settings = {
  hideFromScreenSharing: state === "hidden",
  autoSubmitScreenshots: true,
  recordingSource: "both",
  transcriptionLanguage: "auto",
  speechModel: "base",
  responseEffort: "low",
  clickThrough: false,
  transcriptionVocabulary: "",
  autoSubmitTranscripts: true,
  recordingCapSeconds: 300,
  spaceToRecord: false,
  alwaysOnTop: true,
  theme: "system",
  windowOpacity: 80,
  menuBarOnly: false,
  shortcuts: [
    { action: "captureScreen", accelerator: "CommandOrControl+Shift+S" },
    { action: "toggleRecording", accelerator: "CommandOrControl+Shift+Space" },
    { action: "toggleScreenShareHiding", accelerator: "CommandOrControl+Shift+H" },
    { action: "toggleClickThrough", accelerator: "CommandOrControl+Shift+U" },
    { action: "newConversation", accelerator: "CommandOrControl+Shift+N" },
    { action: "cancelTurn", accelerator: "CommandOrControl+Shift+X" },
  ],
};

const sampleAnswer = `In JavaScript you declare variables with three keywords:

- \`const\` — for bindings you won't reassign (usually the default).
- \`let\` — for bindings you may reassign.
- \`var\` — older syntax; avoid it, since function scope and hoisting can surprise you.

\`\`\`js
const name = "Ada";
let count = 0;
\`\`\``;

function seed(): Db {
  const db: Db = {
    conversations: [],
    messages: [],
    attempts: [],
    attachments: [],
    projects: [{ id: "pr1", name: "orders-api", rootPath: "/Users/me/orders-api", createdAt: now }],
    profiles: [{ id: "p1", name: "Interview prep", instructions: "Answer in two sentences.", projectId: null, provider: "codex", model: null, createdAt: now }],
    documents: [{ id: "d1", profileId: "p1", path: "/Users/me/notes/system-design.md", createdAt: now }],
    settings: structuredClone(defaultSettings),
    recording: { phase: "idle", source: null, conversationId: null, seconds: 0, level: 0 },
    external: { kind: "none" },
    dialog: null,
    active: new Map(),
  };
  if (state === "empty" || params.get("seed") === "none") return db;
  const conversation = (cid: string, title: string, provider: Conversation["provider"], minutesAgo: number): Conversation => ({
    id: cid, title, provider, model: provider === "codex" ? "gpt-6-luna" : null, projectId: null, profileId: null,
    createdAt: now - minutesAgo * 60_000, updatedAt: now - minutesAgo * 60_000,
  });
  db.conversations.push(conversation("c1", "JavaScript variables", "codex", 2), conversation("c2", "Quicksort complexity", "claude", 120), conversation("c3", "Standup notes", "codex", 2880));
  const message = (mid: string, role: Message["role"], content: string, minutesAgo: number): Message => ({
    id: mid, conversationId: "c1", role, content, providerTurnId: null, createdAt: now - minutesAgo * 60_000,
  });
  db.messages.push(
    message("m1", "user", "Quick sort?", 9),
    message("m2", "assistant", "**Quicksort** picks a *pivot*, partitions the rest, then sorts each side. It averages **O(n log n)**.", 8),
    message("m3", "user", "What are the ways to define a variable in JavaScript?", 3),
    message("m4", "assistant", sampleAnswer, 2),
  );
  db.attempts.push(
    { id: "a1", conversationId: "c1", userMessageId: "m1", assistantMessageId: "m2", provider: "codex", state: "completed", error: null, contextReferences: [], createdAt: now, updatedAt: now },
    { id: "a2", conversationId: "c1", userMessageId: "m3", assistantMessageId: "m4", provider: "codex", state: "completed", error: null, contextReferences: [], createdAt: now, updatedAt: now },
  );
  return db;
}

const db = seed();
const importedSessions = new Set<string>();

class MockError {
  constructor(
    readonly kind: string,
    readonly message: string,
  ) {}
}

const fail = (message: string): never => {
  throw new MockError("invalidInput", message);
};

function conversation(cid: unknown): Conversation {
  return db.conversations.find((c) => c.id === cid) ?? fail(`conversation ${String(cid)} not found`);
}

function touch(c: Conversation) {
  c.updatedAt = Date.now();
  db.conversations.sort((a, b) => b.updatedAt - a.updatedAt);
}

function detail(cid: unknown) {
  const c = conversation(cid);
  return {
    conversation: c,
    messages: db.messages.filter((m) => m.conversationId === c.id),
    attempts: db.attempts.filter((a) => a.conversationId === c.id),
    attachments: db.attachments.filter((a) => a.conversationId === c.id).map(({ text: _text, ...attachment }) => attachment),
  };
}

type ChannelLike = { id: number };

function stream(channel: ChannelLike, attempt: TurnAttempt, prompt: string) {
  let index = 0;
  const send = (event: TurnEvent) => window.__TAURI_INTERNALS__.runCallback(channel.id, { index: index++, message: event });
  const failing = prompt.includes(FAIL_MARKER);
  const reply = failing ? "" : `Mock answer to: ${prompt}`;
  const words = reply.split(/(?<= )/);
  let canceled = false;
  db.active.set(attempt.id, () => {
    canceled = true;
  });
  let streamed = "";
  const step = (position: number) => {
    const finished = canceled || position >= words.length;
    if (!finished) {
      streamed += words[position];
      send({ type: "delta", text: words[position] });
      setTimeout(() => step(position + 1), STREAM_STEP_MS);
      return;
    }
    db.active.delete(attempt.id);
    const assistantMessage: Message | null = streamed
      ? { id: id("m"), conversationId: attempt.conversationId, role: "assistant", content: streamed, providerTurnId: null, createdAt: Date.now() }
      : null;
    if (assistantMessage) db.messages.push(assistantMessage);
    attempt.state = failing ? "failed" : canceled ? "canceled" : "completed";
    attempt.error = failing ? "Mock provider failure" : null;
    attempt.assistantMessageId = assistantMessage?.id ?? null;
    send({ type: "finished", attempt: { ...attempt }, assistantMessage });
  };
  setTimeout(() => step(0), STREAM_STEP_MS);
}

function recordingFinished(finished: RecordingEvent["finished"]) {
  db.recording = { phase: "idle", source: null, conversationId: null, seconds: 0, level: 0 };
  void emit("recording-event", { finished } satisfies RecordingEvent);
}

type Args = Record<string, unknown>;

const handlers: Record<string, (args: Args) => unknown> = {
  list_conversations: () => db.conversations,
  create_conversation: ({ provider, model }) => {
    const c: Conversation = {
      id: id("c"), title: "New conversation", provider: provider as Conversation["provider"], model: (model as string | null) ?? null,
      projectId: null, profileId: null, createdAt: Date.now(), updatedAt: Date.now(),
    };
    db.conversations.unshift(c);
    return c;
  },
  get_conversation: ({ conversationId }) => detail(conversationId),
  submit_turn: ({ conversationId, text, attachmentIds, onEvent }): SubmittedTurn => {
    const c = conversation(conversationId);
    const prompt = String(text).trim();
    if (!prompt) fail("message is empty");
    if (db.attempts.some((a) => a.conversationId === c.id && db.active.has(a.id))) fail("a turn is already running in this conversation");
    const userMessage: Message = { id: id("m"), conversationId: c.id, role: "user", content: prompt, providerTurnId: null, createdAt: Date.now() };
    for (const attachmentId of attachmentIds as string[]) {
      const attachment = db.attachments.find((a) => a.id === attachmentId && a.conversationId === c.id && a.messageId === null);
      if (!attachment) fail(`attachment ${attachmentId} is not an unsent draft of this conversation`);
      else attachment.messageId = userMessage.id;
    }
    db.messages.push(userMessage);
    if (c.title === "New conversation") c.title = prompt.slice(0, 60);
    touch(c);
    const attempt: TurnAttempt = {
      id: id("a"), conversationId: c.id, userMessageId: userMessage.id, assistantMessageId: null, provider: c.provider, state: "streaming",
      error: null, contextReferences: [], createdAt: Date.now(), updatedAt: Date.now(),
    };
    db.attempts.push(attempt);
    stream(onEvent as ChannelLike, attempt, prompt);
    return { attempt: { ...attempt }, userMessage };
  },
  cancel_turn: ({ attemptId }) => {
    const cancel = db.active.get(String(attemptId));
    cancel?.();
    return cancel !== undefined;
  },
  reconcile_turn: () => "unsupported",
  // Like the backend, copies a continued session's earlier turns in once, marked with their provider turn ID.
  refresh_conversation: ({ conversationId }) => {
    const c = conversation(conversationId);
    const imported = db.messages.some((m) => m.conversationId === c.id && m.providerTurnId !== null);
    if (imported || !importedSessions.has(c.id)) return 0;
    const at = Date.now() - 600_000;
    db.messages.push(
      { id: id("m"), conversationId: c.id, role: "user", content: "Earlier question from the CLI", providerTurnId: "turn-1", createdAt: at },
      { id: id("m"), conversationId: c.id, role: "assistant", content: "Earlier answer from the CLI", providerTurnId: "turn-1", createdAt: at + 1 },
    );
    return 1;
  },
  check_external_activity: () => {
    const activity = db.external;
    db.external = { kind: "none" };
    return activity;
  },
  list_provider_sessions: ({ provider }) =>
    provider === "claude"
      ? [{ id: "cc-1", title: "Release planning", cwd: "/Users/me/app", updatedAt: now - 1_800_000 }]
      : [{ id: "cli-1", title: "Fix the parser", cwd: "/Users/me/repo", updatedAt: now - 3_600_000 }],
  list_models: ({ provider }) =>
    provider === "codex"
      ? [{ id: "gpt-6-luna", displayName: "GPT-6 Luna", isDefault: true, acceptsImages: true }]
      : provider === "claude"
        ? ["opus", "sonnet", "haiku"].map((m) => ({ id: m, displayName: `Claude ${m}`, isDefault: false, acceptsImages: true }))
        : [],
  import_provider_session: ({ provider, title }) => {
    const c = handlers.create_conversation({ provider, model: null }) as Conversation;
    c.title = String(title);
    importedSessions.add(c.id);
    return c;
  },
  add_project: ({ path }) => {
    const project: Project = { id: id("pr"), name: String(path).split("/").at(-1) ?? "project", rootPath: String(path), createdAt: Date.now() };
    db.projects.push(project);
    return project;
  },
  list_projects: () => db.projects,
  remove_project: ({ projectId }) => {
    db.projects = db.projects.filter((p) => p.id !== projectId);
    return null;
  },
  set_conversation_project: ({ conversationId, projectId }) => Object.assign(conversation(conversationId), { projectId: projectId ?? null }),
  delete_conversation: ({ conversationId }) => {
    const c = conversation(conversationId);
    if (db.attempts.some((a) => a.conversationId === c.id && db.active.has(a.id))) fail("stop the running reply before deleting this conversation");
    db.conversations = db.conversations.filter((x) => x.id !== c.id);
    db.messages = db.messages.filter((m) => m.conversationId !== c.id);
    db.attachments = db.attachments.filter((a) => a.conversationId !== c.id);
    return null;
  },
  list_profiles: () => [...db.profiles].sort((a, b) => a.name.localeCompare(b.name)),
  create_profile: ({ name }) => {
    const trimmed = String(name).trim();
    if (!trimmed) fail("profile name is empty");
    const profile: Profile = { id: id("p"), name: trimmed, instructions: "", projectId: null, provider: null, model: null, createdAt: Date.now() };
    db.profiles.push(profile);
    return profile;
  },
  update_profile: ({ profile }) => {
    const updated = profile as Profile;
    const index = db.profiles.findIndex((p) => p.id === updated.id);
    if (index < 0) fail(`profile ${updated.id} not found`);
    db.profiles[index] = { ...updated };
    return db.profiles[index];
  },
  delete_profile: ({ profileId }) => {
    db.profiles = db.profiles.filter((p) => p.id !== profileId);
    db.documents = db.documents.filter((d) => d.profileId !== profileId);
    for (const c of db.conversations) if (c.profileId === profileId) c.profileId = null;
    return null;
  },
  set_conversation_profile: ({ conversationId, profileId }) => Object.assign(conversation(conversationId), { profileId: profileId ?? null }),
  list_profile_documents: ({ profileId }) => db.documents.filter((d) => d.profileId === profileId),
  add_profile_document: ({ profileId, path }) => {
    if (String(path).endsWith(".env")) fail(".env: looks like a secret or lock file. Nothing was attached.");
    const document: ProfileDocument = { id: id("d"), profileId: String(profileId), path: String(path), createdAt: Date.now() };
    db.documents.push(document);
    return document;
  },
  remove_profile_document: ({ documentId }) => {
    db.documents = db.documents.filter((d) => d.id !== documentId);
    return null;
  },
  discard_attachment: ({ attachmentId }) => {
    const before = db.attachments.length;
    db.attachments = db.attachments.filter((a) => !(a.id === attachmentId && a.messageId === null));
    if (db.attachments.length === before) fail(`attachment ${String(attachmentId)} is not an unsent draft`);
    return null;
  },
  capture_screen: ({ conversationId }) => {
    const attachment: Attachment = {
      id: id("att"), conversationId: conversation(conversationId).id, messageId: null, kind: "screenshot",
      path: "/mock/screenshot.png", width: 1512, height: 982, createdAt: Date.now(),
    };
    db.attachments.push(attachment);
    return attachment;
  },
  attach_document: ({ conversationId, path }) => {
    if (String(path).endsWith(".env")) fail(".env: looks like a secret or lock file. Nothing was attached.");
    const attachment: Attachment = {
      id: id("att"), conversationId: conversation(conversationId).id, messageId: null, kind: "document",
      path: String(path), width: 0, height: 0, createdAt: Date.now(),
    };
    db.attachments.push(attachment);
    return attachment;
  },
  start_recording: ({ conversationId, source }) => {
    if (db.recording.phase !== "idle") fail("A recording is already running.");
    db.recording = { phase: "recording", source: source as RecordingSource, conversationId: conversation(conversationId).id, seconds: 3, level: 0.2 };
    return null;
  },
  stop_recording: () => {
    const { conversationId, source } = db.recording;
    if (db.recording.phase !== "recording" || !conversationId || !source) fail("Nothing is recording.");
    db.recording = { ...db.recording, phase: "transcribing" };
    setTimeout(() => recordingFinished({ outcome: "transcript", conversationId: conversationId ?? "", text: "What is a closure in JavaScript?", source: source ?? "both", seconds: 3 }), 300);
    return null;
  },
  cancel_recording: () => {
    const { conversationId, phase } = db.recording;
    if (phase !== "recording" || !conversationId) return false;
    recordingFinished({ outcome: "canceled", conversationId });
    return true;
  },
  recording_status: () => db.recording,
  speech_status: () => ({ whisperInstalled: true, modelInstalled: true, modelDownloadBytes: 147_951_465 }),
  download_speech_model: () => ({ whisperInstalled: true, modelInstalled: true, modelDownloadBytes: 147_951_465 }),
  shortcut_status: () => db.settings.shortcuts.map(({ action, accelerator }) => ({ action, accelerator, error: null })),
  get_settings: () => db.settings,
  update_settings: ({ settings }) => {
    const next = { ...(settings as Settings) };
    if (next.shortcuts.length === 0) next.shortcuts = structuredClone(defaultSettings.shortcuts);
    // The backend parses accelerators, so `KeyN` and `N` are the same key.
    const accelerators = next.shortcuts.map((s) => s.accelerator.replace(/\b(Key|Digit)(?=\w$)/, ""));
    if (new Set(accelerators).size !== accelerators.length) fail("A shortcut is used for two actions");
    next.windowOpacity = Math.min(100, Math.max(MIN_WINDOW_OPACITY, next.windowOpacity));
    db.settings = next;
    void emit("settings", next);
    return next;
  },
  "plugin:dialog|open": () => {
    const picked = db.dialog;
    db.dialog = null;
    return picked;
  },
};

mockWindows("main");
mockConvertFileSrc("macos");
mockIPC(
  (command, payload) => {
    const handler = handlers[command];
    if (!handler) return null;
    // Real IPC serializes both ways; copying keeps the UI from sharing objects with this in-memory database.
    // Errors cross the boundary as plain objects, like serialized AppError.
    try {
      const result = handler((payload ?? {}) as Args);
      return result === undefined ? null : structuredClone(result);
    } catch (error) {
      if (error instanceof MockError) throw { kind: error.kind, message: error.message };
      throw error;
    }
  },
  { shouldMockEvents: true },
);

declare global {
  interface Window {
    __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void };
    __mock: { db: Db; emit: typeof emit };
  }
}
window.__mock = { db, emit };

const view = params.get("view");
if (view === "settings" || view === "profiles" || view === "chat") useView.setState({ view });
if (params.get("sidebar") === "0") useView.setState({ sidebarOpen: false });
if (params.get("sidebar") === "1") useView.setState({ sidebarOpen: true });

// Preview-only states that come from live events.
setTimeout(() => {
  if (state === "recording") db.recording = { phase: "recording", source: "both", conversationId: "c1", seconds: 14, level: 0.22 };
  if (state === "streaming") useChat.setState({ streaming: { c1: { attemptId: "a9", conversationId: "c1", text: "Closures capture the variables of their enclosing scope, so a function" } } });
  if (state === "error") useChat.setState({ error: "Codex is not signed in. Run `codex login` in a terminal, then try again." });
}, 300);

// Stands in for the desktop seen through the transparent window.
document.documentElement.style.background =
  "radial-gradient(circle at 20% 20%, #5b7fa6 0, transparent 45%), radial-gradient(circle at 80% 70%, #c9a27a 0, transparent 40%), linear-gradient(135deg, #24384f, #6b8fae 55%, #d8c3a5)";
