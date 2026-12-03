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
let unsaved: Partial<Settings> = {};
let savesInFlight = 0;

export const useSettings = create<SettingsState>()((set, get) => ({
  settings: null,
  load: async () => {
    set({ settings: await commands.getSettings() });
  },
  update: (patch) => {
    const current = get().settings;
    if (!current) return Promise.resolve(null);
    // Shown at once; the save sends every change made since the last one.
    set({ settings: { ...current, ...patch } });
    unsaved = { ...unsaved, ...patch };
    savesInFlight++;
    const saved = queue.then(async () => {
      try {
        const changes = unsaved;
        unsaved = {};
        if (Object.keys(changes).length === 0) return null;
        // Only the changed fields are applied, onto what is stored now, so a stale copy here never overwrites newer values.
        const stored = await commands.getSettings();
        const result = await commands.updateSettings({ ...stored, ...changes });
        // The backend may normalize values (defaults, clamping); newer changes still waiting to be saved stay shown.
        const newerChanges = Object.keys(unsaved).length > 0;
        if (!newerChanges) set({ settings: result });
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
