import { ArrowUp, Camera, Check, LoaderCircle, Mic, Paperclip, Square, Trash } from "lucide-react";
import { useLayoutEffect, useRef, type KeyboardEvent } from "react";
import { AttachmentList } from "./Chat";
import { SCREENSHOT_PROMPT, useChat } from "./chat-store";
import { sourceLabel } from "./labels";
import { useRecording } from "./recording-store";
import { IconButton, Kbd } from "./ui";

export function Composer() {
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
  const streaming = useChat((s) => (s.detail ? s.streaming[s.detail.conversation.id] : undefined));
  const submit = useChat((s) => s.submit);
  const cancel = useChat((s) => s.cancel);
  const input = useRef<HTMLTextAreaElement>(null);
  const hasScreenshot = drafts.some((draft) => draft.kind === "screenshot");

  // Grows the box with its text up to its max height.
  useLayoutEffect(() => {
    const box = input.current;
    if (!box) return;
    box.style.height = "auto";
    box.style.height = `${box.scrollHeight}px`;
  }, [text]);

  // Set synchronously, so a second Enter during the send cannot start another one.
  const sending = useRef(false);

  async function send() {
    if (streaming || sending.current) return;
    const prompt = text.trim() || (hasScreenshot ? SCREENSHOT_PROMPT : "");
    if (!prompt) return;
    sending.current = true;
    try {
      if (!useChat.getState().detail) await createConversation();
      const accepted = await submit(prompt, drafts.map((draft) => draft.id));
      if (accepted) setText("");
    } finally {
      sending.current = false;
    }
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
      <div className="mx-auto max-w-3xl overflow-hidden rounded-[22px] border border-black/10 bg-white/70 shadow-xl shadow-black/10 backdrop-blur-xl dark:border-white/10 dark:bg-zinc-900/60 dark:shadow-black/40 see-through:bg-white/95 dark:see-through:bg-zinc-900/95">
        <RecordingStrip />
        {drafts.length > 0 && (
          <div className="px-3 pt-3">
            <AttachmentList attachments={drafts} align="start" onRemove={(id) => void discardAttachment(id)} />
          </div>
        )}
        <div className="flex items-end gap-1 p-1.5">
          <IconButton
            icon={recording ? Square : Mic}
            label={recording ? "Stop recording (⌘⇧Space)" : "Record and transcribe (⌘⇧Space)"}
            tone={recording ? "danger" : "primary"}
            size="lg"
            className={recording ? "animate-pulse" : undefined}
            disabled={recordingPhase === "transcribing"}
            onClick={() => void toggleRecording()}
          />
          <IconButton icon={Camera} label="Ask about the screen (⌘⇧S)" size="lg" onClick={() => void captureScreen()} />
          <IconButton icon={Paperclip} label="Attach documents (text, code, PDF, DOCX)" size="lg" onClick={() => void attachDocuments()} />
          <textarea
            ref={input}
            rows={1}
            className="max-h-40 min-h-10 flex-1 resize-none bg-transparent px-2 py-2.5 text-[15px] leading-5 text-zinc-900 outline-none placeholder:text-zinc-400 dark:text-zinc-100 dark:placeholder:text-zinc-500"
            placeholder={hasScreenshot ? "Ask about the screenshot, or just send…" : "Ask anything…"}
            value={text}
            onChange={(event) => setText(event.target.value)}
            onKeyDown={onKeyDown}
          />
          {streaming ? (
            <IconButton icon={Square} label="Stop the answer (⌘⇧X)" size="lg" className="bg-black/5 dark:bg-white/10" onClick={() => void cancel()} />
          ) : (
            <IconButton icon={ArrowUp} label="Send (Enter)" tone="primary" size="lg" disabled={!text.trim() && !hasScreenshot} onClick={() => void send()} />
          )}
        </div>
      </div>
      <div className="mx-auto mt-1.5 flex max-w-3xl justify-center gap-3 text-[11px] text-zinc-500 see-through:hidden">
        <span>
          <Kbd>Enter</Kbd> send
        </span>
        <span>
          <Kbd>⇧ Enter</Kbd> new line
        </span>
      </div>
    </div>
  );
}

function formatSeconds(seconds: number) {
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** Live recording state inside the composer: source, elapsed time, input level, and its actions. */
function RecordingStrip() {
  const status = useRecording((s) => s.status);
  const toggle = useRecording((s) => s.toggle);
  const cancel = useRecording((s) => s.cancel);
  if (!status || status.phase === "idle") return null;
  if (status.phase === "transcribing") {
    return (
      <div className="flex items-center gap-2 border-b border-black/5 bg-blue-500/10 px-4 py-2 text-[13px] text-blue-800 dark:border-white/5 dark:text-blue-200">
        <LoaderCircle size={15} className="animate-spin" /> Transcribing on this Mac…
      </div>
    );
  }
  const level = Math.min(1, (status.level ?? 0) * 3);
  return (
    <div className="flex items-center gap-3 border-b border-black/5 bg-red-500/10 px-4 py-2 text-[13px] text-red-800 dark:border-white/5 dark:text-red-200">
      <span className="size-2 animate-pulse rounded-full bg-red-500" aria-hidden="true" />
      <span className="font-medium">Listening</span>
      <span className="text-red-700/70 dark:text-red-200/60">{status.source ? sourceLabel[status.source] : ""}</span>
      <span className="font-mono tabular-nums">{formatSeconds(status.seconds ?? 0)}</span>
      <span className="flex h-4 items-center gap-0.5" aria-label="Input level">
        {[0.3, 0.6, 1, 0.7, 0.4].map((weight, index) => (
          <span key={index} className="w-1 rounded-full bg-red-500 transition-all" style={{ height: `${Math.max(3, level * weight * 16)}px` }} />
        ))}
      </span>
      <span className="flex-1" />
      <IconButton icon={Trash} label="Discard recording (⌘⇧X)" size="sm" onClick={() => void cancel()} />
      <IconButton icon={Check} label="Stop and transcribe (⌘⇧Space)" size="sm" onClick={() => void toggle()} />
    </div>
  );
}
