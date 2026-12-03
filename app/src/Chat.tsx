import { convertFileSrc } from "@tauri-apps/api/core";
import { Camera, Check, Copy, EyeOff, FileText, Folder, Mic, MousePointerClick, RefreshCw, Sparkles, X } from "lucide-react";
import { displayAccelerator } from "./shortcut-keys";
import { useEffect, useRef, useState, type ReactNode } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import type { Attachment, Message, TurnAttempt, TurnState } from "./bindings";
import { useChat } from "./chat-store";
import { cliLabel, providerLabel } from "./labels";
import { ConversationProfilePicker } from "./Profiles";
import { useSettings } from "./settings-store";
import { Banner, cx, Kbd, Select, TextAction } from "./ui";

const stateNotice: Partial<Record<TurnState, string>> = {
  canceled: "Stopped",
  failed: "Failed",
  unknownDelivery: "Delivery unknown — the provider may or may not have received this",
};

const retryable: ReadonlySet<TurnState> = new Set<TurnState>(["failed", "unknownDelivery"]);

export function Conversation() {
  const detail = useChat((s) => s.detail);
  const refreshFromProvider = useChat((s) => s.refreshFromProvider);
  const streamingHere = useChat((s) => (s.detail ? s.streaming[s.detail.conversation.id] : undefined));
  const bottom = useRef<HTMLDivElement>(null);

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [detail, streamingHere?.text]);

  if (!detail || detail.messages.length === 0) return <EmptyState />;

  const cli = cliLabel[detail.conversation.provider];
  const attemptByUserMessage = new Map(detail.attempts.map((attempt) => [attempt.userMessageId, attempt]));
  const attachmentsByMessage = Map.groupBy(
    detail.attachments.filter((attachment) => attachment.messageId !== null),
    (attachment) => attachment.messageId,
  );

  return (
    <div className="flex-1 overflow-y-auto">
      <div className="mx-auto max-w-3xl space-y-5 px-5 pt-1 pb-6">
        <div className="flex flex-wrap items-center gap-1.5">
          <ProjectPicker projectId={detail.conversation.projectId} />
          <ConversationProfilePicker profileId={detail.conversation.profileId} />
          {cli && (
            <TextAction className="flex items-center gap-1 text-zinc-500" title={`Add turns made in ${cli} to this conversation`} onClick={() => void refreshFromProvider()}>
              <RefreshCw size={12} /> Refresh from {cli}
            </TextAction>
          )}
        </div>
        {detail.messages.map((message) => (
          <MessageView
            key={message.id}
            message={message}
            attempt={attemptByUserMessage.get(message.id)}
            attachments={attachmentsByMessage.get(message.id) ?? []}
            cli={cli}
          />
        ))}
        {streamingHere && <Answer content={streamingHere.text} streaming />}
        <div ref={bottom} />
      </div>
    </div>
  );
}

function EmptyState() {
  const hints = [
    { icon: Mic, text: "Transcribe what you hear", keys: "⌘⇧Space" },
    { icon: Camera, text: "Ask about the screen", keys: "⌘⇧S" },
    { icon: EyeOff, text: "Hide from screen sharing", keys: "⌘⇧H" },
  ];
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-5 px-8 text-center">
      <div className="grid size-12 place-items-center rounded-2xl bg-gradient-to-br from-blue-500 to-indigo-600 text-white shadow-lg shadow-indigo-900/30">
        <Sparkles size={22} />
      </div>
      <div>
        <h1 className="text-lg font-semibold text-zinc-900 dark:text-white">What can I help with?</h1>
        <p className="mt-1 text-sm text-zinc-500">Type below, or use a shortcut from any app.</p>
      </div>
      <ul className="w-full max-w-xs space-y-1.5">
        {hints.map(({ icon: Icon, text, keys }) => (
          <li key={keys} className="flex items-center gap-2.5 rounded-xl border border-black/5 bg-white/40 px-3 py-2 text-left text-[13px] dark:border-white/5 dark:bg-white/[0.04]">
            <Icon size={15} className="text-zinc-500" />
            <span className="flex-1 text-zinc-700 dark:text-zinc-300">{text}</span>
            <Kbd>{keys}</Kbd>
          </li>
        ))}
      </ul>
    </div>
  );
}

const ADD_PROJECT = "__add__";

function ProjectPicker({ projectId }: { projectId: string | null }) {
  const projects = useChat((s) => s.projects);
  const setProject = useChat((s) => s.setProject);
  const addProject = useChat((s) => s.addProject);
  return (
    <span className="inline-flex items-center gap-1" title="Read-only project files quoted into answers">
      <Folder size={13} className="text-zinc-500" />
      <Select
        compact
        aria-label="Project context"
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
      </Select>
    </span>
  );
}

type MessageViewProps = { message: Message; attempt: TurnAttempt | undefined; attachments: Attachment[]; cli: string | undefined };

function MessageView({ message, attempt, attachments, cli }: MessageViewProps) {
  const submit = useChat((s) => s.submit);
  const reconcile = useChat((s) => s.reconcile);
  const notice = attempt && stateNotice[attempt.state];
  const isUser = message.role === "user";

  return (
    <div className={cx("space-y-1.5", isUser && "flex flex-col items-end")}>
      {attachments.length > 0 && <AttachmentList attachments={attachments} align="end" />}
      {isUser ? (
        <p className="max-w-[80%] rounded-2xl rounded-br-md bg-gradient-to-b from-blue-500 to-indigo-600 px-3.5 py-2 text-[14px] leading-snug whitespace-pre-wrap text-white shadow-sm">
          {message.content}
        </p>
      ) : (
        <Answer content={message.content} />
      )}
      {message.providerTurnId !== null && <Meta>From {cli ?? "the provider's own client"}</Meta>}
      {attempt && attempt.contextReferences.length > 0 && (
        <Meta>
          <FileText size={11} className="inline" /> Sent context: {attempt.contextReferences.map((r) => `${r.path}:${r.startLine}-${r.endLine}`).join(", ")}
        </Meta>
      )}
      {notice && (
        <div className="flex flex-wrap items-center justify-end gap-1 text-xs text-zinc-500">
          <span className={cx(attempt.state !== "canceled" && "text-amber-700 dark:text-amber-300")}>{notice}</span>
          {attempt.error && (
            <span className="max-w-64 truncate" title={attempt.error}>
              · {attempt.error}
            </span>
          )}
          {attempt.state === "unknownDelivery" && attempt.provider !== "fixture" && (
            <TextAction onClick={() => void reconcile(attempt.id)}>Check with {providerLabel[attempt.provider]}</TextAction>
          )}
          {retryable.has(attempt.state) && attachments.length === 0 && <TextAction onClick={() => void submit(message.content)}>Send again</TextAction>}
        </div>
      )}
    </div>
  );
}

function Meta({ children }: { children: ReactNode }) {
  return <div className="max-w-[80%] truncate rounded-md text-[11px] text-zinc-500 see-through:bg-white/80 see-through:px-1.5 dark:see-through:bg-zinc-900/80">{children}</div>;
}

function Answer({ content, streaming }: { content: string; streaming?: boolean }) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    await navigator.clipboard.writeText(content);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  }
  return (
    <div className="group relative">
      <div
        className={cx(
          "prose prose-zinc max-w-none text-[15px] leading-relaxed dark:prose-invert",
          "see-through:rounded-2xl see-through:bg-white/90 see-through:px-4 see-through:py-3 see-through:shadow-lg see-through:shadow-black/10 dark:see-through:bg-zinc-900/90",
          "prose-code:rounded prose-code:bg-black/5 prose-code:px-1 prose-code:py-0.5 prose-code:font-normal prose-code:before:content-none prose-code:after:content-none dark:prose-code:bg-white/10",
          "prose-pre:rounded-xl prose-pre:border prose-pre:border-white/10 prose-pre:bg-zinc-950/85 prose-pre:text-[13px] [&_pre_code]:bg-transparent [&_pre_code]:p-0",
          "prose-headings:font-semibold prose-a:text-blue-600 dark:prose-a:text-blue-300",
        )}
      >
        {content ? <Markdown remarkPlugins={[remarkGfm]}>{content}</Markdown> : <TypingDots />}
        {streaming && content && <span className="ml-0.5 inline-block h-4 w-1.5 animate-pulse rounded-sm bg-blue-500 align-middle" />}
      </div>
      {!streaming && content && (
        <button
          type="button"
          onClick={() => void copy()}
          className="mt-1 inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] text-zinc-500 opacity-0 transition group-hover:opacity-100 hover:bg-black/5 dark:hover:bg-white/10"
        >
          {copied ? <Check size={12} /> : <Copy size={12} />} {copied ? "Copied" : "Copy"}
        </button>
      )}
    </div>
  );
}

function TypingDots() {
  return (
    <span className="inline-flex gap-1 py-2" aria-label="Thinking">
      {[0, 150, 300].map((delay) => (
        <span key={delay} className="size-1.5 animate-bounce rounded-full bg-zinc-400" style={{ animationDelay: `${delay}ms` }} />
      ))}
    </span>
  );
}

type AttachmentListProps = { attachments: Attachment[]; align: "start" | "end"; onRemove?: (attachmentId: string) => void };

export function AttachmentList({ attachments, align, onRemove }: AttachmentListProps) {
  return (
    <div className={cx("flex flex-wrap items-start gap-2", align === "end" ? "justify-end" : "justify-start")}>
      {attachments.map((attachment) => (
        <div key={attachment.id} className="group relative">
          {attachment.kind === "screenshot" ? (
            <img
              src={convertFileSrc(attachment.path)}
              alt={`Screenshot ${attachment.width}×${attachment.height}`}
              className="h-20 rounded-xl border border-black/10 object-cover shadow-sm dark:border-white/10"
            />
          ) : (
            <span
              title={attachment.path}
              className="flex max-w-52 items-center gap-1.5 rounded-xl border border-black/10 bg-white/60 py-1.5 pr-7 pl-2 text-xs dark:border-white/10 dark:bg-white/5"
            >
              <FileText size={14} className="shrink-0 text-blue-500" />
              <span className="truncate">{attachment.path.split("/").at(-1)}</span>
            </span>
          )}
          {onRemove && (
            <button
              type="button"
              aria-label={`Remove ${attachment.kind}`}
              className="absolute top-1 right-1 grid size-5 place-items-center rounded-full bg-black/70 text-white"
              onClick={() => onRemove(attachment.id)}
            >
              <X size={11} />
            </button>
          )}
        </div>
      ))}
    </div>
  );
}

export function StatusBanners() {
  const hidden = useSettings((s) => s.settings?.hideFromScreenSharing);
  const clickThrough = useSettings((s) => s.settings?.clickThrough);
  const clickThroughKey = useSettings((s) => s.settings?.shortcuts.find((binding) => binding.action === "toggleClickThrough")?.accelerator);
  const error = useChat((s) => s.error);
  const dismissError = useChat((s) => s.dismissError);
  return (
    <>
      {hidden && (
        <div className="mx-auto mb-1 flex items-center gap-1.5 rounded-full border border-amber-500/30 bg-amber-500/10 px-2.5 py-0.5 text-[11px] font-medium text-amber-800 dark:text-amber-200">
          <EyeOff size={12} /> Hidden from screen sharing · not guaranteed for every app
        </div>
      )}
      {clickThrough && (
        <div className="mx-auto mb-1 flex items-center gap-1.5 rounded-full border border-blue-500/30 bg-blue-500/10 px-2.5 py-0.5 text-[11px] font-medium text-blue-800 dark:text-blue-200">
          <MousePointerClick size={12} /> Click-through on{clickThroughKey ? ` · ${displayAccelerator(clickThroughKey)} to turn off` : ""}
        </div>
      )}
      {error && (
        <Banner tone="danger" onDismiss={dismissError}>
          <span className="whitespace-pre-line">{error}</span>
        </Banner>
      )}
    </>
  );
}

export function ExternalActivityBanner() {
  const warning = useChat((s) => s.externalWarning);
  const sendHeldAnyway = useChat((s) => s.sendHeldAnyway);
  const dismiss = useChat((s) => s.dismissExternalWarning);
  const refreshFromProvider = useChat((s) => s.refreshFromProvider);
  const provider = useChat((s) => s.detail?.conversation.provider);
  if (!warning) return null;
  const cli = (provider && cliLabel[provider]) ?? "another client";
  const running = warning.activity.kind === "running";
  const message = running
    ? `${cli} is answering in this session right now. Sending now may interleave the two conversations.`
    : `${warning.activity.kind === "newTurns" ? warning.activity.count : 0} turn(s) were added in ${cli} since this conversation last saw the session.`;
  return (
    <Banner
      tone="warning"
      onDismiss={dismiss}
      actions={
        <>
          {!running && (
            <TextAction
              onClick={() => {
                dismiss();
                void refreshFromProvider();
              }}
            >
              Refresh first
            </TextAction>
          )}
          <TextAction onClick={() => void sendHeldAnyway()}>Send anyway</TextAction>
          <TextAction onClick={dismiss}>{running ? "Wait" : "Cancel"}</TextAction>
        </>
      }
    >
      {message} Your message has not been sent.
    </Banner>
  );
}
