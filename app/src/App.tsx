import { useEffect } from "react";
import { commands, events } from "./bindings";
import { Conversation, ExternalActivityBanner, StatusBanners } from "./Chat";
import { useChat } from "./chat-store";
import { Composer } from "./Composer";
import { ProfileEditor } from "./Profiles";
import { useProfiles } from "./profiles-store";
import { listenForRecordings, useRecording } from "./recording-store";
import { SettingsPage } from "./Settings";
import { listenForSettings, useSettings } from "./settings-store";
import { Sidebar } from "./Sidebar";
import { Toolbar } from "./Toolbar";
import { useView } from "./view-store";

export default function App() {
  const view = useView((s) => s.view);
  const sidebarOpen = useView((s) => s.sidebarOpen);
  useStartup();
  useShortcuts();
  useWindowOpacity();

  return (
    <div className="flex h-full text-zinc-900 dark:text-zinc-100">
      {sidebarOpen && <Sidebar />}
      <main className="flex min-w-0 flex-1 flex-col">
        <Toolbar />
        <StatusBanners />
        {view === "profiles" && <ProfileEditor />}
        {view === "settings" && <SettingsPage />}
        {view === "chat" && (
          <>
            <Conversation />
            <ExternalActivityBanner />
            <Composer />
          </>
        )}
      </main>
    </div>
  );
}

function useStartup() {
  useEffect(() => {
    void useChat.getState().load();
    void useProfiles.getState().load();
    void useSettings.getState().load();
    void useRecording.getState().refreshSpeech();
    const unlisteners = [listenForSettings(), listenForRecordings()];
    return () => {
      for (const unlisten of unlisteners) void unlisten.then((stop) => stop());
    };
  }, []);
}

/** The backend fades the native blur; this fades the page's tint and keeps text legible over what shows through. */
function useWindowOpacity() {
  const opacity = useSettings((s) => s.settings?.windowOpacity ?? 100);
  useEffect(() => {
    const root = document.documentElement;
    root.style.setProperty("--window-opacity", String(opacity / 100));
    root.toggleAttribute("data-see-through", opacity < SEE_THROUGH_BELOW);
  }, [opacity]);
}

const SEE_THROUGH_BELOW = 70;

function useShortcuts() {
  useEffect(() => {
    void commands.shortcutStatus().then((statuses) => {
      const failed = statuses.filter((status) => status.error !== null);
      if (failed.length > 0) {
        const list = failed.map((status) => `${status.accelerator} (${status.error})`).join(", ");
        useChat.setState({ error: `Some global shortcuts could not be registered: ${list}` });
      }
    });
    function onSpace(event: KeyboardEvent) {
      if (event.key !== " " || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      if (event.defaultPrevented || event.isComposing || !useSettings.getState().settings?.spaceToRecord) return;
      const target = event.target;
      if (target instanceof Element && target.closest("input, textarea, select, button, a[href], summary, [contenteditable], [role='textbox'], [role='switch'], [role='button'], [role='dialog'], dialog")) return;
      event.preventDefault();
      if (!event.repeat) void useRecording.getState().toggle();
    }
    window.addEventListener("keydown", onSpace);
    const unlisten = events.shortcutTriggered.listen(({ payload }) => {
      const chat = useChat.getState();
      switch (payload.action) {
        case "captureScreen":
          void chat.captureScreen();
          break;
        case "newConversation":
          useView.getState().show("chat");
          void chat.createConversation();
          break;
        case "toggleRecording":
          void useRecording.getState().toggle();
          break;
        case "cancelTurn": {
          // While a recording is being transcribed, the shortcut must not stop an unrelated reply.
          const recordingBusy = (useRecording.getState().status?.phase ?? "idle") !== "idle";
          void useRecording
            .getState()
            .cancel()
            .then((canceledRecording) => {
              if (!canceledRecording && !recordingBusy) void chat.cancel();
            });
          break;
        }
      }
    });
    return () => {
      window.removeEventListener("keydown", onSpace);
      void unlisten.then((stop) => stop());
    };
  }, []);
}
