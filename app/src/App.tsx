import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  commands,
  events,
  PROVIDER_KINDS,
  MAX_VOCABULARY_CHARS,
  RECORDING_SOURCES,
  SPEECH_MODELS,
  TRANSCRIPTION_LANGUAGES,
  type Attachment,
  type Conversation as ConversationSummary,
  type Message,
  type RecordingSource,
  type SpeechModel,
  type TranscriptionLanguage, type ProviderKind, type TurnAttempt, type TurnState } from "./bindings";
import { SCREENSHOT_PROMPT, useChat } from "./chat-store";
import { providerLabel } from "./labels";
import { ConversationProfilePicker, NewConversationProfile, ProfileEditor } from "./Profiles";
import { useProfiles } from "./profiles-store";
import { useView } from "./view-store";
import { WindowSettings } from "./WindowSettings";
import { listenForSettings, useSettings } from "./settings-store";
import { listenForRecordings, useRecording } from "./recording-store";

const stateNotice: Partial<Record<TurnState, string>> = {
  canceled: "Canceled",
  failed: "Failed",
  unknownDelivery: "Delivery unknown — the provider may or may not have received this",
};


const retryable: ReadonlySet<TurnState> = new Set<TurnState>(["failed", "unknownDelivery"]);

export default function App() {
  const load = useChat((s) => s.load);
  useEffect(() => {
    void load();
    void useProfiles.getState().load();
  }, [load]);
  useShortcuts();
  const view = useView((s) => s.view);
  const sidebarOpen = useView((s) => s.sidebarOpen);
  useEffect(() => {
    void useSettings.getState().load();
    void useRecording.getState().refreshSpeech();
    const unlisteners = [listenForSettings(), listenForRecordings()];
    return () => {
      for (const unlisten of unlisteners) void unlisten.then((stop) => stop());
    };
  }, []);

  return (
    <div className="flex h-full">
      {sidebarOpen && <Sidebar />}
      <main className="flex min-w-0 flex-1 flex-col">
        <Toolbar />
        <ShareHidingBadge />
        <RecordingBar />
        <ErrorBanner />
        {view === "profiles" && <ProfileEditor />}
        {view === "settings" && <SettingsPage />}
        {view === "chat" && (
          <>
            <Conversation />
            <ExternalActivityBanner />
            <Composer />
          </>
        )}
      </main>
    </div>
  );
}

function useShortcuts() {
  useEffect(() => {
    void commands.shortcutStatus().then((statuses) => {
      const failed = statuses.filter((status) => status.error !== null);
      if (failed.length > 0) {
        const list = failed.map((status) => `${status.accelerator} (${status.error})`).join(", ");
        useChat.setState({ error: `Some global shortcuts could not be registered: ${list}` });
      }
    });
    const unlisten = events.shortcutTriggered.listen(({ payload }) => {
      const chat = useChat.getState();
      switch (payload.action) {
        case "captureScreen":
          void chat.captureScreen();
          break;
        case "newConversation":
          void chat.createConversation();
          break;
        case "toggleRecording":
          void useRecording.getState().toggle();
          break;
        case "cancelTurn":
          void useRecording
            .getState()
            .cancel()
            .then((canceledRecording) => {
              if (!canceledRecording) void chat.cancel();
            });
          break;
      }
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);
}

function Sidebar() {
  const conversations = useChat((s) => s.conversations);
  const activeId = useChat((s) => s.detail?.conversation.id);
  const open = useChat((s) => s.open);
  const createConversation = useChat((s) => s.createConversation);
  const provider = useChat((s) => s.provider);
  const setProvider = useChat((s) => s.setProvider);
  const model = useChat((s) => s.model);
  const models = useChat((s) => s.models);
  const setModel = useChat((s) => s.setModel);
  const loadSessions = useChat((s) => s.loadSessions);

  return (
    <aside data-tauri-drag-region className="flex w-56 shrink-0 flex-col border-r border-neutral-300/50 pt-9 dark:border-white/10">
      <NewConversationProfile />
      <select
        aria-label="Provider for new conversations"
        className="mx-2 mt-2 rounded-md border border-neutral-300 bg-transparent px-2 py-1 text-sm dark:border-neutral-700"
        value={provider}
        onChange={(event) => void setProvider(event.target.value as ProviderKind)}
      >
        {PROVIDER_KINDS.map((kind) => (
          <option key={kind} value={kind}>
            {providerLabel[kind]}
          </option>
        ))}
      </select>
      {models.length > 0 && (
        <select
          aria-label="Model for new conversations"
          className="mx-2 mt-2 rounded-md border border-neutral-300 bg-transparent px-2 py-1 text-sm dark:border-neutral-700"
          value={model ?? ""}
          onChange={(event) => setModel(event.target.value || null)}
        >
          <option value="">Default model</option>
          {models.map((option) => (
            <option key={option.id} value={option.id}>
              {option.displayName}
              {option.isDefault ? " (default)" : ""}
            </option>
          ))}
        </select>
      )}
      <button
        className="m-2 rounded-md bg-neutral-900 px-3 py-1.5 text-sm text-white dark:bg-neutral-100 dark:text-neutral-900"
        onClick={() => void createConversation()}
      >
        New conversation
      </button>
      {provider === "codex" && (
        <button className="mx-2 mb-2 text-left text-xs text-blue-600 underline" onClick={() => void loadSessions()}>
          Continue a {providerLabel[provider]} session…
        </button>
      )}
      <SessionPicker />
      <nav className="flex-1 overflow-y-auto">
        {conversations.map((conversation) => (
          <ConversationRow
            key={conversation.id}
            conversation={conversation}
            active={conversation.id === activeId}
            onOpen={() => void open(conversation.id)}
          />
        ))}
      </nav>
      <SettingsButton />
    </aside>
  );
}

type ConversationRowProps = { conversation: ConversationSummary; active: boolean; onOpen: () => void };

function ConversationRow({ conversation, active, onOpen }: ConversationRowProps) {
  const deleteConversation = useChat((s) => s.deleteConversation);
  const [confirming, setConfirming] = useState(false);
  const keepsHistory = conversation.provider !== "fixture";

  if (confirming) {
    return (
      <div className="bg-red-50 px-3 py-2 text-xs dark:bg-red-950">
        <p>Delete “{conversation.title}” from this app?</p>
        {keepsHistory && <p className="text-neutral-500">{providerLabel[conversation.provider]} keeps its own copy of the session.</p>}
        <div className="mt-1 flex gap-2">
          <button className="rounded bg-red-600 px-2 py-0.5 text-white" onClick={() => void deleteConversation(conversation.id)}>
            Delete
          </button>
          <button className="rounded border px-2 py-0.5" onClick={() => setConfirming(false)}>
            Keep
          </button>
        </div>
      </div>
    );
  }
  return (
    <div className={`group flex items-center ${active ? "bg-neutral-100 dark:bg-neutral-800" : ""}`}>
      <button onClick={onOpen} className="min-w-0 flex-1 truncate px-3 py-2 text-left text-sm">
        {conversation.title}
      </button>
      <button
        aria-label={`Delete ${conversation.title}`}
        title="Delete conversation"
        className="px-2 text-xs text-neutral-400 opacity-0 group-hover:opacity-100 hover:text-red-600"
        onClick={() => setConfirming(true)}
      >
        ✕
      </button>
    </div>
  );
}

function SessionPicker() {
  const sessions = useChat((s) => s.sessions);
  const importSession = useChat((s) => s.importSession);
  const closeSessions = useChat((s) => s.closeSessions);
  if (sessions === null) return null;
  return (
    <div className="mx-2 mb-2 max-h-64 overflow-y-auto rounded-md border border-neutral-300 text-xs dark:border-neutral-700">
      <div className="flex justify-between px-2 py-1 text-neutral-500">
        <span>{sessions.length === 0 ? "No sessions found" : "Pick a session to continue"}</span>
        <button onClick={closeSessions}>Close</button>
      </div>
      {sessions.map((session) => (
        <button
          key={session.id}
          className="block w-full px-2 py-1 text-left hover:bg-neutral-100 dark:hover:bg-neutral-800"
          onClick={() => void importSession(session)}
        >
          <span className="block truncate">{session.title}</span>
          <span className="block truncate text-neutral-500">
            {new Date(session.updatedAt).toLocaleString()} · {session.cwd}
          </span>
        </button>
      ))}
    </div>
  );
}

const pill = "rounded-full border border-neutral-300/70 px-3 py-1 text-xs hover:bg-black/5 dark:border-white/15 dark:hover:bg-white/10";
const NEW_CONVERSATION = "__new__";

/** Compact top bar; empty areas drag the window, since it has no title bar. */
function Toolbar() {
  const sidebarOpen = useView((s) => s.sidebarOpen);
  const toggleSidebar = useView((s) => s.toggleSidebar);
  const view = useView((s) => s.view);
  const show = useView((s) => s.show);
  const conversations = useChat((s) => s.conversations);
  const detail = useChat((s) => s.detail);
  const open = useChat((s) => s.open);
  const createConversation = useChat((s) => s.createConversation);
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);
  const nextSource = (current: RecordingSource) => RECORDING_SOURCES[(RECORDING_SOURCES.indexOf(current) + 1) % RECORDING_SOURCES.length];

  return (
    <header data-tauri-drag-region className={`flex items-center gap-2 py-2 pr-3 ${sidebarOpen ? "pl-3" : "pl-20"}`}>
      <button className={pill} title={sidebarOpen ? "Hide sidebar" : "Show sidebar"} aria-label="Toggle sidebar" onClick={toggleSidebar}>
        ☰
      </button>
      <select
        aria-label="Conversation"
        className={`${pill} max-w-56 min-w-0 truncate bg-transparent`}
        value={detail?.conversation.id ?? ""}
        onChange={(event) => {
          show("chat");
          if (event.target.value === NEW_CONVERSATION) void createConversation();
          else void open(event.target.value);
        }}
      >
        {!detail && <option value="">No conversation</option>}
        {conversations.map((conversation) => (
          <option key={conversation.id} value={conversation.id}>
            {conversation.title}
          </option>
        ))}
        <option value={NEW_CONVERSATION}>＋ New conversation</option>
      </select>
      {detail && (
        <span className="hidden truncate text-xs text-neutral-500 sm:inline">
          {providerLabel[detail.conversation.provider]} · {detail.conversation.model ?? "default"}
        </span>
      )}
      <div data-tauri-drag-region className="flex-1 self-stretch" />
      {settings && (
        <button
          className={pill}
          title="What the microphone button records; click to change"
          onClick={() => void update({ recordingSource: nextSource(settings.recordingSource) })}
        >
          🎧 {sourceLabel[settings.recordingSource]}
        </button>
      )}
      <button
        className={`${pill} ${view === "settings" ? "bg-black/10 dark:bg-white/15" : ""}`}
        title="Settings"
        aria-label="Settings"
        onClick={() => show(view === "settings" ? "chat" : "settings")}
      >
        ⚙
      </button>
    </header>
  );
}

function SettingsButton() {
  const view = useView((s) => s.view);
  const show = useView((s) => s.show);
  const open = view === "settings";
  return (
    <button
      className={`border-t border-neutral-200 px-3 py-2 text-left text-sm dark:border-neutral-800 ${open ? "bg-neutral-100 dark:bg-neutral-800" : ""}`}
      onClick={() => show(open ? "chat" : "settings")}
    >
      ⚙ Settings
    </button>
  );
}

function SettingsPage() {
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);
  const show = useView((s) => s.show);
  if (!settings) return null;
  return (
    <section className="flex-1 overflow-y-auto p-4 text-sm">
      <div className="mx-auto max-w-md space-y-6">
        <div className="flex items-center justify-between">
          <h2 className="font-medium">Settings</h2>
          <button className="rounded border px-2 py-0.5 text-xs" onClick={() => show("chat")}>
            Done
          </button>
        </div>
        <SettingsSection title="Screenshots">
          <label className="block">
            <span className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={settings.autoSubmitScreenshots}
                onChange={(event) => void update({ autoSubmitScreenshots: event.target.checked })}
              />
              Send screenshots right away (⌘⇧S)
            </span>
            <span className="mt-1 block text-xs text-neutral-500">The full screen image goes to the provider. Turn off to review it first.</span>
          </label>
        </SettingsSection>
        <SettingsSection title="Recording and transcription">
          <SpeechSettings />
        </SettingsSection>
        <SettingsSection title="Window">
          <ShareHidingToggle hidden={settings.hideFromScreenSharing} />
          <WindowSettings />
        </SettingsSection>
      </div>
    </section>
  );
}

function SettingsSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="space-y-3">
      <h3 className="text-xs font-medium tracking-wide text-neutral-500 uppercase">{title}</h3>
      {children}
    </div>
  );
}

const speechModelLabel: Record<SpeechModel, string> = { base: "Base (fast)", medium: "Medium (more accurate, slower)" };

/** Saved on blur, so typing does not write settings on every keystroke. */
function VocabularyField({ saved, onSave }: { saved: string; onSave: (vocabulary: string) => void }) {
  const [draft, setDraft] = useState(saved);
  useEffect(() => setDraft(saved), [saved]);
  return (
    <label className="block">
      <span className="text-neutral-500">Names and terms you often say</span>
      <textarea
        className="block min-h-12 w-full rounded border border-neutral-300 bg-transparent p-1 dark:border-neutral-700"
        maxLength={MAX_VOCABULARY_CHARS}
        placeholder="e.g. Tauri, Zustand, Mykola"
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={() => draft !== saved && onSave(draft)}
      />
    </label>
  );
}

function SpeechSettings() {
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);
  const speech = useRecording((s) => s.speech);
  const downloading = useRecording((s) => s.downloading);
  const downloadModel = useRecording((s) => s.downloadModel);
  const refreshSpeech = useRecording((s) => s.refreshSpeech);
  if (!settings) return null;
  const selectClass = "rounded border border-neutral-300 bg-transparent px-1 dark:border-neutral-700";
  return (
    <div className="space-y-1">
      <div className="flex flex-wrap gap-2">
        <select
          aria-label="Recording source"
          className={selectClass}
          value={settings.recordingSource}
          onChange={(event) => void update({ recordingSource: event.target.value as RecordingSource })}
        >
          {RECORDING_SOURCES.map((source) => (
            <option key={source} value={source}>
              {sourceLabel[source]}
            </option>
          ))}
        </select>
        <select
          aria-label="Transcription language"
          className={selectClass}
          value={settings.transcriptionLanguage}
          onChange={(event) => void update({ transcriptionLanguage: event.target.value as TranscriptionLanguage })}
        >
          {TRANSCRIPTION_LANGUAGES.map((language) => (
            <option key={language} value={language}>
              {languageLabel[language]}
            </option>
          ))}
        </select>
      </div>
      <label className="flex items-center gap-2">
        <input
          type="checkbox"
          checked={settings.autoSubmitTranscripts}
          onChange={(event) => void update({ autoSubmitTranscripts: event.target.checked })}
        />
        Send transcripts right away (⌘⇧Space)
      </label>
      <label className="flex items-center gap-2">
        Model
        <select
          aria-label="Speech model"
          className={selectClass}
          value={settings.speechModel}
          onChange={(event) => {
            const speechModel = SPEECH_MODELS.find((model) => model === event.target.value) ?? "base";
            void update({ speechModel }).then(() => refreshSpeech());
          }}
        >
          {SPEECH_MODELS.map((model) => (
            <option key={model} value={model}>
              {speechModelLabel[model]}
            </option>
          ))}
        </select>
      </label>
      <VocabularyField saved={settings.transcriptionVocabulary} onSave={(transcriptionVocabulary) => void update({ transcriptionVocabulary })} />
      <span className="block text-neutral-500">Audio stays on this Mac; only the transcript is sent.</span>
      {speech && !speech.whisperInstalled && <span className="block text-amber-700">Install whisper.cpp: brew install whisper-cpp</span>}
      {speech && !speech.modelInstalled && (
        <button className="underline" disabled={downloading} onClick={() => void downloadModel()}>
          {downloading ? "Downloading speech model…" : `Download speech model (${Math.round(speech.modelDownloadBytes / 1e6)} MB)`}
        </button>
      )}
    </div>
  );
}

function ShareHidingToggle({ hidden }: { hidden: boolean }) {
  const update = useSettings((s) => s.update);
  return (
    <label className="block">
      <span className="flex items-center gap-2">
        <input type="checkbox" checked={hidden} onChange={(event) => void update({ hideFromScreenSharing: event.target.checked })} />
        Hide from screen sharing (⌘⇧H)
      </span>
      <span className="mt-1 block text-neutral-500">Some sharing and recording apps may still show this window.</span>
    </label>
  );
}

const sourceLabel: Record<RecordingSource, string> = { both: "Mic + system audio", system: "System audio only", microphone: "Microphone only" };
const languageLabel: Record<TranscriptionLanguage, string> = { auto: "Detect language", en: "English", uk: "Ukrainian", pl: "Polish" };

function formatSeconds(seconds: number) {
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

function RecordingBar() {
  const status = useRecording((s) => s.status);
  const toggle = useRecording((s) => s.toggle);
  const cancel = useRecording((s) => s.cancel);
  if (!status || status.phase === "idle") return null;
  if (status.phase === "transcribing") {
    return <div className="bg-blue-50 px-4 py-1 text-xs text-blue-800 dark:bg-blue-950 dark:text-blue-200">Transcribing on this Mac…</div>;
  }
  return (
    <div className="flex items-center gap-3 bg-red-50 px-4 py-1 text-xs text-red-800 dark:bg-red-950 dark:text-red-200">
      <span className="h-2 w-2 animate-pulse rounded-full bg-red-600" aria-hidden="true" />
      <span>
        Recording {status.source ? sourceLabel[status.source] : ""} · {formatSeconds(status.seconds ?? 0)}
      </span>
      <span className="h-1.5 w-20 overflow-hidden rounded bg-red-200 dark:bg-red-900" aria-label="Input level">
        <span className="block h-full bg-red-600" style={{ width: `${Math.min(100, (status.level ?? 0) * 100)}%` }} />
      </span>
      <button className="underline" onClick={() => void toggle()}>
        Stop (⌘⇧Space)
      </button>
      <button className="underline" onClick={() => void cancel()}>
        Discard (⌘⇧X)
      </button>
    </div>
  );
}

function ShareHidingBadge() {
  const hidden = useSettings((s) => s.settings?.hideFromScreenSharing);
  if (!hidden) return null;
  return (
    <div className="bg-amber-50 px-4 py-1 text-xs text-amber-800 dark:bg-amber-950 dark:text-amber-200">
      Hidden from screen sharing — not guaranteed for every app
    </div>
  );
}

function ExternalActivityBanner() {
  const warning = useChat((s) => s.externalWarning);
  const sendHeldAnyway = useChat((s) => s.sendHeldAnyway);
  const dismiss = useChat((s) => s.dismissExternalWarning);
  const refreshFromProvider = useChat((s) => s.refreshFromProvider);
  if (!warning) return null;
  const message =
    warning.activity.kind === "running"
      ? "Codex is answering in another client right now. Sending now may interleave the two conversations."
      : `${warning.activity.count} turn(s) were added in the Codex CLI since this conversation last saw the session.`;
  return (
    <div className="flex flex-wrap items-center gap-2 border-t border-amber-300 bg-amber-50 px-3 py-2 text-xs dark:border-amber-800 dark:bg-amber-950">
      <span className="flex-1">{message} Your message has not been sent.</span>
      {warning.activity.kind === "newTurns" && (
        <button
          className="underline"
          onClick={() => {
            dismiss();
            void refreshFromProvider();
          }}
        >
          Refresh first
        </button>
      )}
      <button className="underline" onClick={() => void sendHeldAnyway()}>
        Send anyway
      </button>
      <button className="underline" onClick={dismiss}>
        {warning.activity.kind === "running" ? "Wait" : "Cancel"}
      </button>
    </div>
  );
}

function ErrorBanner() {
  const error = useChat((s) => s.error);
  const dismissError = useChat((s) => s.dismissError);
  if (!error) return null;
  return (
    <div className="flex items-center justify-between bg-red-50 px-4 py-2 text-sm text-red-800 dark:bg-red-950 dark:text-red-200">
      <span>{error}</span>
      <button onClick={dismissError}>Dismiss</button>
    </div>
  );
}

function Conversation() {
  const detail = useChat((s) => s.detail);
  const refreshFromProvider = useChat((s) => s.refreshFromProvider);
  const streaming = useChat((s) => s.streaming);
  const bottom = useRef<HTMLDivElement>(null);

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [detail, streaming?.text]);

  if (!detail) {
    return (
      <div className="flex flex-1 items-center justify-center px-8 text-center text-sm text-neutral-500">
        Ask anything below, press 🎙 (⌘⇧Space) to transcribe what you hear, or 📷 (⌘⇧S) to ask about the screen.
      </div>
    );
  }

  const attemptByUserMessage = new Map(detail.attempts.map((attempt) => [attempt.userMessageId, attempt]));
  const attachmentsByMessage = Map.groupBy(
    detail.attachments.filter((attachment) => attachment.messageId !== null),
    (attachment) => attachment.messageId,
  );
  const streamingHere = streaming?.conversationId === detail.conversation.id ? streaming : null;

  return (
    <div className="flex-1 space-y-4 overflow-y-auto px-5 pb-4">
      <div className="flex flex-wrap items-center gap-2 text-xs text-neutral-500">
        <ProjectPicker projectId={detail.conversation.projectId} />
        <ConversationProfilePicker profileId={detail.conversation.profileId} />
        {detail.conversation.provider === "codex" && (
          <button className="underline" title="Add turns made in the Codex CLI to this conversation" onClick={() => void refreshFromProvider()}>
            Refresh from Codex
          </button>
        )}
      </div>
      {detail.messages.map((message) => (
        <MessageView
          key={message.id}
          message={message}
          attempt={attemptByUserMessage.get(message.id)}
          attachments={attachmentsByMessage.get(message.id) ?? []}
        />
      ))}
      {streamingHere && <Bubble role="assistant" content={streamingHere.text || "…"} />}
      <div ref={bottom} />
    </div>
  );
}

type MessageViewProps = { message: Message; attempt: TurnAttempt | undefined; attachments: Attachment[] };

const ADD_PROJECT = "__add__";

function ProjectPicker({ projectId }: { projectId: string | null }) {
  const projects = useChat((s) => s.projects);
  const setProject = useChat((s) => s.setProject);
  const addProject = useChat((s) => s.addProject);
  return (
    <select
      aria-label="Project context"
      title="Read-only project files quoted into answers"
      className="rounded border border-neutral-300 bg-transparent px-1 dark:border-neutral-700"
      value={projectId ?? ""}
      onChange={(event) => {
        const value = event.target.value;
        if (value === ADD_PROJECT) void addProject();
        else void setProject(value || null);
      }}
    >
      <option value="">No project</option>
      {projects.map((project) => (
        <option key={project.id} value={project.id} title={project.rootPath}>
          {project.name}
        </option>
      ))}
      <option value={ADD_PROJECT}>Add project…</option>
    </select>
  );
}

function MessageView({ message, attempt, attachments }: MessageViewProps) {
  const submit = useChat((s) => s.submit);
  const reconcile = useChat((s) => s.reconcile);
  const notice = attempt && stateNotice[attempt.state];

  return (
    <div>
      {attachments.length > 0 && <AttachmentList attachments={attachments} align="end" />}
      <Bubble role={message.role} content={message.content} />
      {message.providerTurnId !== null && (
        <div className={`mt-1 text-xs text-neutral-500 ${message.role === "user" ? "text-right" : ""}`}>From the Codex CLI</div>
      )}
      {attempt && attempt.contextReferences.length > 0 && (
        <div className="mt-1 text-right text-xs text-neutral-500" title="Project excerpts sent with this message">
          Sent context: {attempt.contextReferences.map((r) => `${r.path}:${r.startLine}-${r.endLine}`).join(", ")}
        </div>
      )}
      {notice && (
        <div className="mt-1 flex justify-end gap-2 text-xs text-neutral-500">
          <span>{notice}</span>
          {attempt.error && <span title={attempt.error}>· {attempt.error}</span>}
          {attempt.state === "unknownDelivery" && attempt.provider !== "fixture" && (
            <button className="underline" onClick={() => void reconcile(attempt.id)}>
              Check with {providerLabel[attempt.provider]}
            </button>
          )}
          {retryable.has(attempt.state) && attachments.length === 0 && (
            <button className="underline" onClick={() => void submit(message.content)}>
              Send again
            </button>
          )}
        </div>
      )}
    </div>
  );
}

type AttachmentListProps = { attachments: Attachment[]; align: "start" | "end"; onRemove?: (attachmentId: string) => void };

function AttachmentList({ attachments, align, onRemove }: AttachmentListProps) {
  return (
    <div className={`mb-1 flex flex-wrap items-start gap-2 ${align === "end" ? "justify-end" : "justify-start"}`}>
      {attachments.map((attachment) => (
        <div key={attachment.id} className="relative">
          {attachment.kind === "screenshot" ? (
            <img
              src={convertFileSrc(attachment.path)}
              alt={`Screenshot ${attachment.width}×${attachment.height}`}
              className="h-24 rounded-md border border-neutral-300 object-cover dark:border-neutral-700"
            />
          ) : (
            <span
              title={attachment.path}
              className="block max-w-48 truncate rounded-md border border-neutral-300 px-2 py-1 pr-6 text-xs dark:border-neutral-700"
            >
              📄 {fileName(attachment.path)}
            </span>
          )}
          {onRemove && (
            <button
              aria-label={`Remove ${attachment.kind}`}
              className="absolute top-1 right-1 rounded-full bg-black/60 px-1.5 text-xs text-white"
              onClick={() => onRemove(attachment.id)}
            >
              ✕
            </button>
          )}
        </div>
      ))}
    </div>
  );
}

function fileName(path: string): string {
  return path.split("/").at(-1) ?? path;
}

function Bubble({ role, content }: Pick<Message, "role" | "content">) {
  if (role === "user") {
    return (
      <div className="flex justify-end">
        <p className="max-w-[80%] rounded-2xl bg-blue-600/90 px-3 py-1.5 text-sm whitespace-pre-wrap text-white">{content}</p>
      </div>
    );
  }
  return (
    <div className="prose prose-neutral max-w-none text-[15px] leading-relaxed dark:prose-invert prose-code:before:content-none prose-code:after:content-none prose-pre:bg-black/80">
      <Markdown remarkPlugins={[remarkGfm]}>{content}</Markdown>
    </div>
  );
}

const roundButton = "grid size-10 shrink-0 place-items-center rounded-full hover:bg-black/5 dark:hover:bg-white/10";

function Composer() {
  const text = useChat((s) => s.draft);
  const setText = useChat((s) => s.setDraft);
  const recordingPhase = useRecording((s) => s.status?.phase ?? "idle");
  const recording = recordingPhase === "recording";
  const createConversation = useChat((s) => s.createConversation);
  const toggleRecording = useRecording((s) => s.toggle);
  const allAttachments = useChat((s) => s.detail?.attachments);
  const drafts = (allAttachments ?? []).filter((attachment) => attachment.messageId === null);
  const captureScreen = useChat((s) => s.captureScreen);
  const discardAttachment = useChat((s) => s.discardAttachment);
  const attachDocuments = useChat((s) => s.attachDocuments);
  const streaming = useChat((s) => s.streaming);
  const submit = useChat((s) => s.submit);
  const cancel = useChat((s) => s.cancel);

  async function send() {
    if (streaming) return;
    const hasScreenshot = drafts.some((draft) => draft.kind === "screenshot");
    const prompt = text.trim() || (hasScreenshot ? SCREENSHOT_PROMPT : "");
    if (!prompt) return;
    if (!useChat.getState().detail) await createConversation();
    const accepted = await submit(prompt, drafts.map((draft) => draft.id));
    if (accepted) setText("");
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    // Enter sends; Shift+Enter adds a line.
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      void send();
    }
  }

  return (
    <div className="px-3 pb-3">
      {drafts.length > 0 && <AttachmentList attachments={drafts} align="start" onRemove={(id) => void discardAttachment(id)} />}
      <div className="flex items-end gap-2 rounded-3xl border border-neutral-300/70 bg-white/60 p-2 shadow-lg dark:border-white/10 dark:bg-white/5">
        <button
          className={`grid size-10 shrink-0 place-items-center rounded-full text-white ${recording ? "animate-pulse bg-red-600" : "bg-blue-600 hover:bg-blue-500"}`}
          title="Start or stop recording (⌘⇧Space)"
          aria-label={recording ? "Stop recording" : "Start recording"}
          disabled={recordingPhase === "transcribing"}
          onClick={() => void toggleRecording()}
        >
          {recording ? "■" : "🎙"}
        </button>
        <button className={roundButton} title="Capture the screen under the pointer (⌘⇧S)" aria-label="Capture screen" onClick={() => void captureScreen()}>
          📷
        </button>
        <button className={roundButton} title="Attach documents (text, code, PDF, DOCX)" aria-label="Attach documents" onClick={() => void attachDocuments()}>
          📎
        </button>
        <textarea
          rows={1}
          className="max-h-40 min-h-10 flex-1 resize-none bg-transparent px-1 py-2 text-[15px] outline-none placeholder:text-neutral-500"
          placeholder="Type your question and press Enter…"
          value={text}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={onKeyDown}
        />
        {streaming ? (
          <button className={roundButton} title="Stop the answer (⌘⇧X)" aria-label="Stop the answer" onClick={() => void cancel()}>
            ■
          </button>
        ) : (
          <button
            className="grid size-10 shrink-0 place-items-center rounded-full bg-blue-600 text-white hover:bg-blue-500 disabled:opacity-30"
            aria-label="Send"
            title="Send (Enter)"
            disabled={!text.trim() && !drafts.some((draft) => draft.kind === "screenshot")}
            onClick={() => void send()}
          >
            ➤
          </button>
        )}
      </div>
    </div>
  );
}
