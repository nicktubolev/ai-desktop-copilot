import { Headphones, PanelLeft, Settings } from "lucide-react";
import { RECORDING_SOURCES, type RecordingSource } from "./bindings";
import { useChat } from "./chat-store";
import { providerLabel, sourceLabel } from "./labels";
import { useSettings } from "./settings-store";
import { cx, IconButton, Pill } from "./ui";
import { useView } from "./view-store";

function nextSource(current: RecordingSource): RecordingSource {
  return RECORDING_SOURCES[(RECORDING_SOURCES.indexOf(current) + 1) % RECORDING_SOURCES.length];
}

/** Slim top bar. The window has no title bar, so empty space here drags it and the left gap clears the traffic lights. */
export function Toolbar() {
  const sidebarOpen = useView((s) => s.sidebarOpen);
  const toggleSidebar = useView((s) => s.toggleSidebar);
  const view = useView((s) => s.view);
  const show = useView((s) => s.show);
  const detail = useChat((s) => s.detail);
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);

  return (
    <header data-tauri-drag-region className={cx("flex h-11 shrink-0 items-center gap-1.5 pr-2.5 see-through:bg-white/85 dark:see-through:bg-zinc-900/85", sidebarOpen ? "pl-2" : "pl-[78px]")}>
      <IconButton icon={PanelLeft} label={sidebarOpen ? "Hide sidebar" : "Show sidebar"} size="sm" onClick={toggleSidebar} />
      <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2 px-1">
        {detail && view === "chat" && (
          <>
            <span data-tauri-drag-region className="truncate text-[13px] font-semibold text-zinc-800 dark:text-zinc-100">
              {detail.conversation.title}
            </span>
            <span data-tauri-drag-region className="hidden shrink-0 rounded-full bg-black/5 px-2 py-0.5 text-[11px] text-zinc-500 sm:inline dark:bg-white/10 dark:text-zinc-400">
              {providerLabel[detail.conversation.provider]}
              {detail.conversation.model ? ` · ${detail.conversation.model}` : ""}
            </span>
          </>
        )}
      </div>
      {settings && (
        <Pill
          icon={Headphones}
          title="What the microphone button records. Click to change."
          onClick={() => void update({ recordingSource: nextSource(settings.recordingSource) })}
        >
          {sourceLabel[settings.recordingSource]}
        </Pill>
      )}
      <IconButton
        icon={Settings}
        label="Settings"
        size="sm"
        className={view === "settings" ? "bg-black/10 dark:bg-white/15" : undefined}
        onClick={() => show(view === "settings" ? "chat" : "settings")}
      />
    </header>
  );
}
