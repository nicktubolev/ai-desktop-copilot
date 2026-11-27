import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { create } from "zustand";
import { commands, DOCUMENT_EXTENSIONS, type Profile, type ProfileDocument } from "./bindings";
import { describe, useChat } from "./chat-store";

type ProfilesState = {
  profiles: Profile[];
  /** Whether the profile editor replaces the conversation view. */
  open: boolean;
  /** Profile open in the editor, if any. */
  editing: Profile | null;
  documents: ProfileDocument[];
  load: () => Promise<void>;
  create: (name: string) => Promise<void>;
  edit: (profile: Profile | null) => Promise<void>;
  save: (profile: Profile) => Promise<void>;
  remove: (profileId: string) => Promise<void>;
  addDocuments: () => Promise<void>;
  removeDocument: (documentId: string) => Promise<void>;
};

async function guarded(work: () => Promise<void>) {
  try {
    await work();
  } catch (error) {
    useChat.setState({ error: describe(error) });
  }
}

export const useProfiles = create<ProfilesState>()((set, get) => ({
  profiles: [],
  open: false,
  editing: null,
  documents: [],

  load: () =>
    guarded(async () => {
      set({ profiles: await commands.listProfiles() });
    }),

  create: (name) =>
    guarded(async () => {
      const profile = await commands.createProfile(name);
      await get().load();
      await get().edit(profile);
    }),

  edit: (profile) =>
    guarded(async () => {
      set({ editing: profile, documents: profile ? await commands.listProfileDocuments(profile.id) : [] });
    }),

  save: (profile) =>
    guarded(async () => {
      const saved = await commands.updateProfile(profile);
      set({ editing: saved });
      await get().load();
    }),

  remove: (profileId) =>
    guarded(async () => {
      await commands.deleteProfile(profileId);
      set({ editing: null, documents: [] });
      if (useChat.getState().newProfileId === profileId) useChat.setState({ newProfileId: null });
      await get().load();
      const open = useChat.getState().detail?.conversation.id;
      if (open) await useChat.getState().open(open);
    }),

  addDocuments: () =>
    guarded(async () => {
      const profile = get().editing;
      if (!profile) return;
      const picked = await openDialog({
        multiple: true,
        title: `Add documents to ${profile.name}`,
        filters: [{ name: "Documents", extensions: [...DOCUMENT_EXTENSIONS] }],
      });
      if (picked === null) return;
      const refusals: string[] = [];
      for (const path of picked) {
        try {
          await commands.addProfileDocument(profile.id, path);
        } catch (error) {
          refusals.push(describe(error));
        }
      }
      set({ documents: await commands.listProfileDocuments(profile.id) });
      if (refusals.length > 0) useChat.setState({ error: refusals.join("\n") });
    }),

  removeDocument: (documentId) =>
    guarded(async () => {
      const profile = get().editing;
      await commands.removeProfileDocument(documentId);
      if (profile) set({ documents: await commands.listProfileDocuments(profile.id) });
    }),
}));
