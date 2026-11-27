import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { commands, events, PROVIDER_KINDS, type Attachment, type Message, type ProviderKind, type TurnAttempt, type TurnState } from "./bindings";
import { SCREENSHOT_PROMPT, useChat } from "./chat-store";
import { listenForSettings, useSettings } from "./settings-store";

const stateNotice: Partial<Record<TurnState, string>> = {
  canceled: "Canceled",
  failed: "Failed",
  unknownDelivery: "Delivery unknown — the provider may or may not have received this",
};

const providerLabel: Record<ProviderKind, string> = {
  codex: "Codex",
  fixture: "Fixture (offline test)",
};

const retryable: ReadonlySet<TurnState> = new Set<TurnState>(["failed", "unknownDelivery"]);

export default function App() {
  const load = useChat((s) => s.load);
  useEffect(() => {
    void load();
  }, [load]);
  useShortcuts();
  useEffect(() => {
    void useSettings.getState().load();
    const unlisten = listenForSettings();
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  return (
    <div className="flex h-full">
      <Sidebar />
      <main className="flex min-w-0 flex-1 flex-col">
        <ShareHidingBadge />
        <ErrorBanner />
        <Conversation />
        <Composer />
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
        case "cancelTurn":
          void chat.cancel();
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
    <aside className="flex w-56 shrink-0 flex-col border-r border-neutral-200 dark:border-neutral-800">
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
      {provider !== "fixture" && (
        <button className="mx-2 mb-2 text-left text-xs text-blue-600 underline" onClick={() => void loadSessions()}>
          Continue a {providerLabel[provider]} session…
        </button>
      )}
      <SessionPicker />
      <nav className="flex-1 overflow-y-auto">
        {conversations.map((conversation) => (
          <button
            key={conversation.id}
            onClick={() => void open(conversation.id)}
            className={`block w-full truncate px-3 py-2 text-left text-sm ${
              conversation.id === activeId ? "bg-neutral-100 dark:bg-neutral-800" : ""
            }`}
          >
            {conversation.title}
          </button>
        ))}
      </nav>
      <SettingsPanel />
    </aside>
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

function SettingsPanel() {
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);
  if (!settings) return null;
  return (
    <div className="space-y-3 border-t border-neutral-200 p-3 text-xs dark:border-neutral-800">
      <label className="block">
        <span className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={settings.autoSubmitScreenshots}
            onChange={(event) => void update({ autoSubmitScreenshots: event.target.checked })}
          />
          Send screenshots right away (⌘⇧S)
        </span>
        <span className="mt-1 block text-neutral-500">The full screen image goes to the provider. Turn off to review it first.</span>
      </label>
      <ShareHidingToggle hidden={settings.hideFromScreenSharing} />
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

function ShareHidingBadge() {
  const hidden = useSettings((s) => s.settings?.hideFromScreenSharing);
  if (!hidden) return null;
  return (
    <div className="bg-amber-50 px-4 py-1 text-xs text-amber-800 dark:bg-amber-950 dark:text-amber-200">
      Hidden from screen sharing — not guaranteed for every app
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
  const streaming = useChat((s) => s.streaming);
  const bottom = useRef<HTMLDivElement>(null);

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [detail, streaming?.text]);

  if (!detail) {
    return <div className="flex flex-1 items-center justify-center text-sm text-neutral-500">Start a new conversation.</div>;
  }

  const attemptByUserMessage = new Map(detail.attempts.map((attempt) => [attempt.userMessageId, attempt]));
  const attachmentsByMessage = Map.groupBy(
    detail.attachments.filter((attachment) => attachment.messageId !== null),
    (attachment) => attachment.messageId,
  );
  const streamingHere = streaming?.conversationId === detail.conversation.id ? streaming : null;

  return (
    <div className="flex-1 space-y-3 overflow-y-auto p-4">
      <div className="text-xs text-neutral-500">
        {providerLabel[detail.conversation.provider]} · {detail.conversation.model ?? "default model"}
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

function MessageView({ message, attempt, attachments }: MessageViewProps) {
  const submit = useChat((s) => s.submit);
  const notice = attempt && stateNotice[attempt.state];

  return (
    <div>
      {attachments.length > 0 && <Thumbnails attachments={attachments} align="end" />}
      <Bubble role={message.role} content={message.content} />
      {notice && (
        <div className="mt-1 flex justify-end gap-2 text-xs text-neutral-500">
          <span>{notice}</span>
          {attempt.error && <span title={attempt.error}>· {attempt.error}</span>}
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

function Thumbnails({ attachments, align }: { attachments: Attachment[]; align: "start" | "end" }) {
  return (
    <div className={`mb-1 flex gap-2 ${align === "end" ? "justify-end" : "justify-start"}`}>
      {attachments.map((attachment) => (
        <img
          key={attachment.id}
          src={convertFileSrc(attachment.path)}
          alt={`Screenshot ${attachment.width}×${attachment.height}`}
          className="h-24 rounded-md border border-neutral-300 object-cover dark:border-neutral-700"
        />
      ))}
    </div>
  );
}

function Bubble({ role, content }: Pick<Message, "role" | "content">) {
  const isUser = role === "user";
  return (
    <div className={`flex ${isUser ? "justify-end" : "justify-start"}`}>
      <div
        className={`prose prose-sm max-w-[85%] rounded-lg px-3 py-2 text-sm dark:prose-invert ${
          isUser ? "bg-blue-600 text-white" : "bg-neutral-100 dark:bg-neutral-800"
        }`}
      >
        {isUser ? <p className="whitespace-pre-wrap">{content}</p> : <Markdown remarkPlugins={[remarkGfm]}>{content}</Markdown>}
      </div>
    </div>
  );
}

function Composer() {
  const [text, setText] = useState("");
  const hasConversation = useChat((s) => s.detail !== null);
  const allAttachments = useChat((s) => s.detail?.attachments);
  const drafts = (allAttachments ?? []).filter((attachment) => attachment.messageId === null);
  const captureScreen = useChat((s) => s.captureScreen);
  const streaming = useChat((s) => s.streaming);
  const submit = useChat((s) => s.submit);
  const cancel = useChat((s) => s.cancel);

  async function send() {
    if (streaming) return;
    const prompt = text.trim() || (drafts.length > 0 ? SCREENSHOT_PROMPT : "");
    if (!prompt) return;
    const accepted = await submit(prompt, drafts.map((draft) => draft.id));
    if (accepted) setText("");
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === "Enter" && event.metaKey) {
      event.preventDefault();
      void send();
    }
  }

  return (
    <div className="border-t border-neutral-200 p-3 dark:border-neutral-800">
      {drafts.length > 0 && <Thumbnails attachments={drafts} align="start" />}
      <div className="flex gap-2">
      <button
        className="rounded-md border px-2 text-sm"
        title="Capture the screen under the pointer (⌘⇧S)"
        onClick={() => void captureScreen()}
      >
        📷
      </button>
      <textarea
        className="min-h-16 flex-1 resize-none rounded-md border border-neutral-300 bg-transparent p-2 text-sm dark:border-neutral-700"
        placeholder={hasConversation ? "Ask something… (⌘Enter to send)" : "Create a conversation first"}
        disabled={!hasConversation}
        value={text}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={onKeyDown}
      />
      {streaming ? (
        <button className="rounded-md border px-3 text-sm" onClick={() => void cancel()}>
          Cancel
        </button>
      ) : (
        <button
          className="rounded-md bg-blue-600 px-3 text-sm text-white disabled:opacity-40"
          disabled={!hasConversation || (!text.trim() && drafts.length === 0)}
          onClick={() => void send()}
        >
          Send
        </button>
      )}
      </div>
    </div>
  );
}
