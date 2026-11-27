import { create } from "zustand";
import { commands, events, type Settings } from "./bindings";

type SettingsState = {
  settings: Settings | null;
  load: () => Promise<void>;
  /** Resolves to the reason when the backend rejects the change. */
  update: (patch: Partial<Settings>) => Promise<string | null>;
};

export const useSettings = create<SettingsState>()((set, get) => ({
  settings: null,
  load: async () => {
    set({ settings: await commands.getSettings() });
  },
  update: async (patch) => {
    const current = get().settings;
    if (!current) return null;
    try {
      set({ settings: await commands.updateSettings({ ...current, ...patch }) });
      return null;
    } catch (error) {
      return typeof error === "object" && error !== null && "message" in error ? String(error.message) : String(error);
    }
  },
}));

/** The backend also changes settings (for example from a global shortcut); keep the UI in step. */
export function listenForSettings() {
  return events.settings.listen(({ payload }) => useSettings.setState({ settings: payload }));
}
