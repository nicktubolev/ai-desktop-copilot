import { create } from "zustand";
import { commands, events, type Settings } from "./bindings";

type SettingsState = {
  settings: Settings | null;
  load: () => Promise<void>;
  update: (patch: Partial<Settings>) => Promise<void>;
};

export const useSettings = create<SettingsState>()((set, get) => ({
  settings: null,
  load: async () => {
    set({ settings: await commands.getSettings() });
  },
  update: async (patch) => {
    const current = get().settings;
    if (!current) return;
    set({ settings: await commands.updateSettings({ ...current, ...patch }) });
  },
}));

/** The backend also changes settings (for example from a global shortcut); keep the UI in step. */
export function listenForSettings() {
  return events.settings.listen(({ payload }) => useSettings.setState({ settings: payload }));
}
