import { Channel } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useSettings } from "./settings-store";
import { create } from "zustand";
import {
  commands,
  DOCUMENT_EXTENSIONS,
  PROVIDER_KINDS,
  type AppError,
  type Conversation,
  type ConversationDetail,
  type ExternalActivity,
  type Profile,
  type Project,
  type ProviderKind,
  type ProviderModel,
  type ProviderSession,
  type TurnEvent,
} from "./bindings";
import { cliLabel } from "./labels";
import { reduceStreaming, type Streaming } from "./streaming";

type ChatState = {
  conversations: Conversation[];
  detail: ConversationDetail | null;
  /** In-flight replies by conversation; each conversation runs at most one turn at a time. */
  streaming: Partial<Record<string, Streaming>>;
  error: string | null;
  /** Composer text, shared so a transcript can be placed there for review. */
  draft: string;
  setDraft: (draft: string) => void;
  projects: Project[];
  addProject: () => Promise<void>;
  setProject: (projectId: string | null) => Promise<void>;
  /** Profile applied to conversations created from now on. */
  newProfileId: string | null;
  /** Selecting a profile also selects its preferred provider and model. */
  chooseNewProfile: (profile: Profile | null) => Promise<void>;
  setConversationProfile: (profileId: string | null) => Promise<void>;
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
  /** Removes the local copy; the provider keeps its own session history. */
  deleteConversation: (conversationId: string) => Promise<void>;
  discardAttachment: (attachmentId: string) => Promise<void>;
  /** Sends to the open conversation unless a pinned `conversationId` is given. Resolves false when nothing was sent. */
  submit: (text: string, attachmentIds?: string[], conversationId?: string) => Promise<boolean>;
  /** Set when the provider's own client changed the session; the held message waits for the user's choice. */
  externalWarning: { activity: Exclude<ExternalActivity, { kind: "none" }>; held: HeldMessage } | null;
  sendHeldAnyway: () => Promise<void>;
  dismissExternalWarning: () => void;
  captureScreen: () => Promise<void>;
  /** Picks files and attaches their locally extracted text as drafts of the open conversation. */
  attachDocuments: () => Promise<void>;
  cancel: () => Promise<void>;
  /** Copies turns made in the provider's own client into the open conversation. */
  refreshFromProvider: () => Promise<void>;
  /** Asks the provider whether an unknown-delivery turn arrived; never resends it. */
  reconcile: (attemptId: string) => Promise<void>;
  dismissError: () => void;
};

type HeldMessage = { text: string; attachmentIds: string[]; conversationId: string };

export const SCREENSHOT_PROMPT =
  "Identify the task or question in this screenshot and answer it concisely. If the image is unreadable, say what is missing.";

function isAppError(error: unknown): error is AppError {
  return typeof error === "object" && error !== null && "kind" in error && "message" in error;
}

export function describe(error: unknown): string {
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

  function setStreaming(conversationId: string, next: Streaming | null) {
    const { [conversationId]: _replaced, ...others } = get().streaming;
    set({ streaming: next ? { ...others, [conversationId]: next } : others });
  }

  async function send({ text, attachmentIds, conversationId }: HeldMessage): Promise<boolean> {
    // Pinned at submit time: switching conversations later cannot reroute this turn's events.
    const onEvent = new Channel<TurnEvent>();
    let attemptId: string | null = null;
    const pending: TurnEvent[] = [];
    const apply = (event: TurnEvent) => {
      if (attemptId === null) {
        pending.push(event);
        return;
      }
      setStreaming(conversationId, reduceStreaming(get().streaming[conversationId] ?? null, attemptId, event));
      if (event.type === "finished") void guarded(() => refresh(conversationId));
    };
    onEvent.onmessage = apply;
    try {
      const submitted = await commands.submitTurn(conversationId, text, attachmentIds, onEvent);
      attemptId = submitted.attempt.id;
      setStreaming(conversationId, { attemptId, conversationId, text: "" });
      // Events that arrived before the attempt ID are applied first, so deltas stay in order.
      pending.splice(0).forEach(apply);
    } catch (error) {
      set({ error: describe(error) });
      return false;
    }
    // The turn is running; a failed refresh only delays showing the stored user message.
    await guarded(() => refresh(conversationId));
    return true;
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
    streaming: {},
    error: null,
    draft: "",
    projects: [],

    addProject: () =>
      guarded(async () => {
        const path = await openDialog({ directory: true, title: "Choose a project folder (read-only)" });
        if (typeof path !== "string") return;
        const project = await commands.addProject(path);
        set({ projects: await commands.listProjects() });
        await get().setProject(project.id);
      }),

    setProject: (projectId) =>
      guarded(async () => {
        const conversationId = get().detail?.conversation.id;
        if (!conversationId) return;
        await commands.setConversationProject(conversationId, projectId);
        await refresh(conversationId);
      }),
    setDraft: (draft) => set({ draft }),
    newProfileId: null,

    chooseNewProfile: async (profile) => {
      set({ newProfileId: profile?.id ?? null });
      if (!profile?.provider) return;
      await get().setProvider(profile.provider);
      set({ model: profile.model });
    },

    setConversationProfile: (profileId) =>
      guarded(async () => {
        const conversationId = get().detail?.conversation.id;
        if (!conversationId) return;
        await commands.setConversationProfile(conversationId, profileId);
        await refresh(conversationId);
      }),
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
        // Copying the session's earlier turns shows its history and sets the baseline for later activity warnings.
        await commands.refreshConversation(conversation.id).catch(() => null);
        set({ conversations: [conversation, ...get().conversations], sessions: null });
        await get().open(conversation.id);
      }),

    load: () =>
      guarded(async () => {
        const [conversations, projects] = await Promise.all([commands.listConversations(), commands.listProjects()]);
        set({ conversations, projects });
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
        const created = await commands.createConversation(get().provider, get().model);
        const profileId = get().newProfileId;
        const conversation = profileId ? await commands.setConversationProfile(created.id, profileId) : created;
        set({ conversations: [conversation, ...get().conversations] });
        await get().open(conversation.id);
      }),

    deleteConversation: (conversationId) =>
      guarded(async () => {
        await commands.deleteConversation(conversationId);
        const conversations = get().conversations.filter((conversation) => conversation.id !== conversationId);
        set({ conversations });
        if (get().detail?.conversation.id !== conversationId) return;
        set({ detail: null, draft: "" });
        const next = conversations[0];
        if (next) await get().open(next.id);
      }),

    discardAttachment: (attachmentId) =>
      guarded(async () => {
        const conversationId = get().detail?.conversation.id;
        await commands.discardAttachment(attachmentId);
        if (conversationId) await refresh(conversationId);
      }),

    submit: async (text, attachmentIds = [], pinnedConversationId) => {
      const conversationId = pinnedConversationId ?? get().detail?.conversation.id;
      if (!conversationId) return false;
      const provider = get().conversations.find((conversation) => conversation.id === conversationId)?.provider;
      if (provider && cliLabel[provider]) {
        // Best effort: if the check itself fails, the send reports the real problem.
        const activity = await commands.checkExternalActivity(conversationId).catch(() => null);
        if (activity && activity.kind !== "none") {
          set({ externalWarning: { activity, held: { text, attachmentIds, conversationId } } });
          return false;
        }
      }
      return send({ text, attachmentIds, conversationId });
    },

    externalWarning: null,

    sendHeldAnyway: async () => {
      const warning = get().externalWarning;
      if (!warning) return;
      set({ externalWarning: null });
      const sent = await send(warning.held);
      if (sent && get().draft.trim() === warning.held.text) set({ draft: "" });
    },

    dismissExternalWarning: () => set({ externalWarning: null }),

    captureScreen: () =>
      guarded(async () => {
        if (!get().detail) await get().createConversation();
        // Pinned now: switching conversations while capturing cannot reroute the screenshot.
        const conversationId = get().detail?.conversation.id;
        if (!conversationId) return;
        const attachment = await commands.captureScreen(conversationId);
        const autoSubmit = useSettings.getState().settings?.autoSubmitScreenshots ?? false;
        if (autoSubmit) {
          await get().submit(SCREENSHOT_PROMPT, [attachment.id], conversationId);
        } else {
          await refresh(conversationId);
        }
      }),

    attachDocuments: () =>
      guarded(async () => {
        const picked = await openDialog({
          multiple: true,
          title: "Attach documents",
          filters: [{ name: "Documents", extensions: [...DOCUMENT_EXTENSIONS] }],
        });
        if (picked === null || picked.length === 0) return;
        if (!get().detail) await get().createConversation();
        const conversationId = get().detail?.conversation.id;
        if (!conversationId) return;
        const refusals: string[] = [];
        for (const path of picked) {
          try {
            await commands.attachDocument(conversationId, path);
          } catch (error) {
            refusals.push(describe(error));
          }
        }
        await refresh(conversationId);
        if (refusals.length > 0) set({ error: refusals.join("\n") });
      }),

    cancel: () =>
      guarded(async () => {
        const conversationId = get().detail?.conversation.id;
        const streaming = conversationId ? get().streaming[conversationId] : undefined;
        if (streaming) await commands.cancelTurn(streaming.attemptId);
      }),

    refreshFromProvider: () =>
      guarded(async () => {
        const conversationId = get().detail?.conversation.id;
        if (!conversationId) return;
        const added = await commands.refreshConversation(conversationId);
        await refresh(conversationId);
        if (added === null) set({ error: "This provider cannot share its session history with the app." });
      }),

    reconcile: (attemptId) =>
      guarded(async () => {
        const conversationId = get().detail?.conversation.id;
        const outcome = await commands.reconcileTurn(attemptId);
        if (conversationId) await refresh(conversationId);
        if (outcome === "stillRunning") set({ error: "The provider is still answering this message. Check again shortly." });
        if (outcome === "unsupported") set({ error: "This provider cannot look the message up. Send it again only if you know it was lost." });
      }),

    dismissError: () => set({ error: null }),
  };
});
