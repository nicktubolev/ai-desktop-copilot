import { useEffect, useState } from "react";
import { commands, MIN_WINDOW_OPACITY, THEMES, type ShortcutAction, type ShortcutStatus, type Theme } from "./bindings";
import { useSettings } from "./settings-store";
import { acceleratorFrom, displayAccelerator } from "./shortcut-keys";

const themeLabel: Record<Theme, string> = { system: "Match macOS", light: "Light", dark: "Dark" };

const actionLabel: Record<ShortcutAction, string> = {
  captureScreen: "Capture screen",
  toggleRecording: "Start/stop recording",
  toggleScreenShareHiding: "Hide from screen sharing",
  newConversation: "New conversation",
  cancelTurn: "Cancel",
};

export function WindowSettings() {
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);
  const opacity = settings?.windowOpacity ?? 100;
  useEffect(() => {
    document.documentElement.style.setProperty("--window-opacity", String(opacity / 100));
  }, [opacity]);
  if (!settings) return null;
  return (
    <div className="space-y-2">
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={settings.alwaysOnTop} onChange={(event) => void update({ alwaysOnTop: event.target.checked })} />
        Pin window
      </label>
      <p className="-mt-1 text-xs text-neutral-500">Stays above other apps, on every desktop and next to full-screen apps.</p>
      <label className="flex items-center gap-2">
        Theme
        <select
          className="rounded border border-neutral-300 bg-transparent px-1 dark:border-neutral-700"
          value={settings.theme}
          onChange={(event) => void update({ theme: THEMES.find((theme) => theme === event.target.value) ?? "system" })}
        >
          {THEMES.map((theme) => (
            <option key={theme} value={theme}>
              {themeLabel[theme]}
            </option>
          ))}
        </select>
      </label>
      <label className="block">
        <span className="flex justify-between">
          Background opacity <span>{settings.windowOpacity}%</span>
        </span>
        <input
          type="range"
          className="w-full"
          min={MIN_WINDOW_OPACITY}
          max={100}
          value={settings.windowOpacity}
          onChange={(event) => void update({ windowOpacity: Number(event.target.value) })}
        />
      </label>
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={settings.menuBarOnly} onChange={(event) => void update({ menuBarOnly: event.target.checked })} />
        Menu bar only (hide Dock icon)
      </label>
      <ShortcutSettings />
    </div>
  );
}

function ShortcutSettings() {
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);
  const [recording, setRecording] = useState<ShortcutAction | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [statuses, setStatuses] = useState<ShortcutStatus[]>([]);

  useEffect(() => {
    void commands.shortcutStatus().then(setStatuses);
  }, [settings?.shortcuts]);

  if (!settings) return null;

  async function rebind(action: ShortcutAction, accelerator: string) {
    if (!settings) return;
    const shortcuts = settings.shortcuts.map((binding) => (binding.action === action ? { action, accelerator } : binding));
    setProblem(await update({ shortcuts }));
    setRecording(null);
  }

  function onKeyDown(action: ShortcutAction, event: React.KeyboardEvent) {
    event.preventDefault();
    if (event.key === "Escape") {
      setRecording(null);
      return;
    }
    const accelerator = acceleratorFrom(event.nativeEvent);
    if (accelerator) void rebind(action, accelerator);
  }

  return (
    <details>
      <summary className="cursor-pointer">Shortcuts</summary>
      <ul className="mt-1 space-y-1">
        {settings.shortcuts.map(({ action, accelerator }) => {
          const failure = statuses.find((status) => status.action === action)?.error;
          return (
            <li key={action} className="flex items-center justify-between gap-2">
              <span>{actionLabel[action]}</span>
              <button
                className={`rounded border px-1 font-mono ${recording === action ? "border-blue-600 text-blue-600" : ""} ${failure ? "border-red-600" : ""}`}
                title={failure ? `macOS refused this shortcut: ${failure}` : "Click, then press the new shortcut (Esc cancels)"}
                onClick={() => setRecording(action)}
                onKeyDown={(event) => recording === action && onKeyDown(action, event)}
                onBlur={() => setRecording(null)}
              >
                {recording === action ? "Press keys…" : displayAccelerator(accelerator)}
              </button>
            </li>
          );
        })}
      </ul>
      {problem && <p className="mt-1 text-red-600">{problem}</p>}
      <button className="mt-1 underline" onClick={() => void update({ shortcuts: [] }).then(setProblem)}>
        Restore defaults
      </button>
    </details>
  );
}
