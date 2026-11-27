import { Channel } from "@tauri-apps/api/core";
import { create } from "zustand";
import {
  commands,
  PROVIDER_KINDS,
  type AppError,
  type Conversation,
  type ConversationDetail,
  type ProviderKind,
  type ProviderModel,
  type ProviderSession,
  type TurnEvent,
} from "./bindings";
import { reduceStreaming, type Streaming } from "./streaming";

type ChatState = {
  conversations: Conversation[];
  detail: ConversationDetail | null;
  streaming: Streaming | null;
  error: string | null;
  provider: ProviderKind;
  /** `null` uses the provider's configured default model. */
  model: string | null;
  models: ProviderModel[];
  sessions: ProviderSession[] | null;
  setProvider: (provider: ProviderKind) => Promise<void>;
  setModel: (model: string | null) => void;
  loadSessions: () => Promise<void>;
  closeSessions: () => void;
  importSession: (session: ProviderSession) => Promise<void>;
  load: () => Promise<void>;
  open: (conversationId: string) => Promise<void>;
  createConversation: () => Promise<void>;
  submit: (text: string) => Promise<boolean>;
  cancel: () => Promise<void>;
  dismissError: () => void;
};

function isAppError(error: unknown): error is AppError {
  return typeof error === "object" && error !== null && "kind" in error && "message" in error;
}

function describe(error: unknown): string {
  if (isAppError(error)) return error.message;
  return String(error);
}

export const useChat = create<ChatState>()((set, get) => {
  async function refresh(conversationId: string) {
    const [conversations, detail] = await Promise.all([
      commands.listConversations(),
      commands.getConversation(conversationId),
    ]);
    const stillOpen = get().detail?.conversation.id === conversationId;
    set({ conversations, ...(stillOpen ? { detail } : {}) });
  }

  async function guarded(work: () => Promise<void>) {
    try {
      await work();
    } catch (error) {
      set({ error: describe(error) });
    }
  }

  return {
    conversations: [],
    detail: null,
    streaming: null,
    error: null,
    provider: PROVIDER_KINDS[0],
    model: null,
    models: [],
    sessions: null,

    setProvider: (provider) =>
      guarded(async () => {
        set({ provider, model: null, models: [], sessions: null });
        const models = await commands.listModels(provider);
        if (get().provider === provider) set({ models });
      }),

    setModel: (model) => set({ model }),

    loadSessions: () =>
      guarded(async () => {
        set({ sessions: await commands.listProviderSessions(get().provider) });
      }),

    closeSessions: () => set({ sessions: null }),

    importSession: (session) =>
      guarded(async () => {
        const conversation = await commands.importProviderSession(get().provider, session.id, session.title);
        set({ conversations: [conversation, ...get().conversations], sessions: null });
        await get().open(conversation.id);
      }),

    load: () =>
      guarded(async () => {
        const conversations = await commands.listConversations();
        set({ conversations });
        void get().setProvider(get().provider);
        const first = conversations[0];
        if (first) await get().open(first.id);
      }),

    open: (conversationId) =>
      guarded(async () => {
        const detail = await commands.getConversation(conversationId);
        set({ detail });
      }),

    createConversation: () =>
      guarded(async () => {
        const conversation = await commands.createConversation(get().provider, get().model);
        set({ conversations: [conversation, ...get().conversations] });
        await get().open(conversation.id);
      }),

    submit: async (text) => {
      const conversationId = get().detail?.conversation.id;
      if (!conversationId) return false;
      // Pinned at submit time: switching conversations later cannot reroute this turn's events.
      const onEvent = new Channel<TurnEvent>();
      let attemptId: string | null = null;
      const pending: TurnEvent[] = [];
      const apply = (event: TurnEvent) => {
        if (attemptId === null) {
          pending.push(event);
          return;
        }
        set({ streaming: reduceStreaming(get().streaming, attemptId, event) });
        if (event.type === "finished") void guarded(() => refresh(conversationId));
      };
      onEvent.onmessage = apply;
      try {
        const submitted = await commands.submitTurn(conversationId, text, onEvent);
        attemptId = submitted.attempt.id;
        set({ streaming: { attemptId, conversationId, text: "" } });
        await refresh(conversationId);
        pending.splice(0).forEach(apply);
        return true;
      } catch (error) {
        set({ error: describe(error) });
        return false;
      }
    },

    cancel: () =>
      guarded(async () => {
        const streaming = get().streaming;
        if (streaming) await commands.cancelTurn(streaming.attemptId);
      }),

    dismissError: () => set({ error: null }),
  };
});
