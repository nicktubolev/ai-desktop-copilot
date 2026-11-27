import { create } from "zustand";
import { commands, events, type RecordingStatus, type SpeechStatus } from "./bindings";
import { useChat } from "./chat-store";
import { useSettings } from "./settings-store";

const POLL_MS = 250;

type RecordingState = {
  status: RecordingStatus | null;
  speech: SpeechStatus | null;
  downloading: boolean;
  toggle: () => Promise<void>;
  cancel: () => Promise<boolean>;
  refreshSpeech: () => Promise<void>;
  downloadModel: () => Promise<void>;
};

let poller: ReturnType<typeof setInterval> | null = null;

async function poll() {
  const status = await commands.recordingStatus();
  useRecording.setState({ status });
  if (status.phase === "idle" && poller) {
    clearInterval(poller);
    poller = null;
  }
}

function startPolling() {
  if (!poller) poller = setInterval(() => void poll(), POLL_MS);
  void poll();
}

export const useRecording = create<RecordingState>()((set, get) => ({
  status: null,
  speech: null,
  downloading: false,

  toggle: async () => {
    const phase = get().status?.phase ?? "idle";
    try {
      if (phase === "recording") {
        await commands.stopRecording();
      } else if (phase === "idle") {
        const chat = useChat.getState();
        if (!chat.detail) await chat.createConversation();
        const conversationId = useChat.getState().detail?.conversation.id;
        const source = useSettings.getState().settings?.recordingSource;
        if (!conversationId || !source) return;
        await commands.startRecording(conversationId, source);
      }
      startPolling();
    } catch (error) {
      useChat.setState({ error: describe(error) });
    }
  },

  cancel: async () => {
    const canceled = await commands.cancelRecording();
    if (canceled) startPolling();
    return canceled;
  },

  refreshSpeech: async () => {
    set({ speech: await commands.speechStatus() });
  },

  downloadModel: async () => {
    set({ downloading: true });
    try {
      set({ speech: await commands.downloadSpeechModel() });
    } catch (error) {
      useChat.setState({ error: describe(error) });
    } finally {
      set({ downloading: false });
    }
  },
}));

function describe(error: unknown): string {
  if (typeof error === "object" && error !== null && "message" in error) return String(error.message);
  return String(error);
}

/** Routes a finished recording: transcripts are sent or placed in the composer; nothing is sent otherwise. */
/** Adds a transcript to the composer of the conversation it was recorded for, keeping anything already typed. */
async function placeInDraft(conversationId: string, text: string) {
  const chat = useChat.getState();
  if (chat.detail?.conversation.id !== conversationId) await chat.open(conversationId);
  const draft = useChat.getState().draft.trim();
  useChat.setState({ draft: draft ? `${draft} ${text}` : text });
}

export function listenForRecordings() {
  return events.recordingEvent.listen(({ payload }) => {
    void poll();
    const finished = payload.finished;
    const chat = useChat.getState();
    switch (finished.outcome) {
      case "transcript": {
        const autoSubmit = useSettings.getState().settings?.autoSubmitTranscripts ?? false;
        if (autoSubmit) {
          // If it cannot be sent (for example a reply is still streaming), keep it for the user instead of losing it.
          void chat.submit(finished.text, [], finished.conversationId).then((sent) => {
            if (!sent) void placeInDraft(finished.conversationId, finished.text);
          });
        } else {
          void placeInDraft(finished.conversationId, finished.text);
        }
        break;
      }
      case "silent":
        useChat.setState({ error: "No speech was detected, so nothing was sent." });
        break;
      case "failed":
        useChat.setState({ error: `${finished.message} Nothing was sent.` });
        break;
      case "canceled":
        break;
    }
  });
}
