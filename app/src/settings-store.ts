import { create } from "zustand";
import { commands, events, type Settings } from "./bindings";

type SettingsState = {
  settings: Settings | null;
  load: () => Promise<void>;
  /** Resolves to the reason when the backend rejects the change. */
  update: (patch: Partial<Settings>) => Promise<string | null>;
};

function reason(error: unknown): string {
  return typeof error === "object" && error !== null && "message" in error ? String(error.message) : String(error);
}

/** Saves run one at a time, so fast changes (such as dragging a slider) cannot race each other. */
let queue: Promise<unknown> = Promise.resolve();
let latestSave = 0;
let savesInFlight = 0;

export const useSettings = create<SettingsState>()((set, get) => ({
  settings: null,
  load: async () => {
    set({ settings: await commands.getSettings() });
  },
  update: (patch) => {
    const current = get().settings;
    if (!current) return Promise.resolve(null);
    // Shown at once; the save sends whatever is newest when its turn comes.
    set({ settings: { ...current, ...patch } });
    const save = ++latestSave;
    savesInFlight++;
    const saved = queue.then(async () => {
      try {
        const newest = get().settings;
        if (!newest) return null;
        const stored = await commands.updateSettings(newest);
        // The backend may normalize values (defaults, clamping); only the last save's answer is current.
        if (save === latestSave) set({ settings: stored });
        return null;
      } catch (error) {
        set({ settings: await commands.getSettings() });
        return reason(error);
      } finally {
        savesInFlight--;
      }
    });
    queue = saved;
    return saved;
  },
}));

/** The backend also changes settings (for example from a global shortcut); keep the UI in step. */
export function listenForSettings() {
  return events.settings.listen(({ payload }) => {
    // While this window's own saves are queued, the event is their echo and could hide a newer local change.
    if (savesInFlight === 0) useSettings.setState({ settings: payload });
  });
}
