import { MessageSquare, Plus, RotateCcw, Settings, Trash, UserRound, X } from "lucide-react";
import { useState } from "react";
import { PROVIDER_KINDS, type Conversation } from "./bindings";
import { useChat } from "./chat-store";
import { cliLabel, providerLabel } from "./labels";
import { NewConversationProfile } from "./Profiles";
import { cx, IconButton, Select, TextAction } from "./ui";
import { useView } from "./view-store";

export function Sidebar() {
  const conversations = useChat((s) => s.conversations);
  const activeId = useChat((s) => s.detail?.conversation.id);
  const open = useChat((s) => s.open);
  const createConversation = useChat((s) => s.createConversation);
  const provider = useChat((s) => s.provider);
  const setProvider = useChat((s) => s.setProvider);
  const model = useChat((s) => s.model);
  const models = useChat((s) => s.models);
  const setModel = useChat((s) => s.setModel);
  const loadSessions = useChat((s) => s.loadSessions);
  const view = useView((s) => s.view);
  const show = useView((s) => s.show);

  return (
    <aside className="flex w-60 shrink-0 flex-col border-r border-black/5 bg-white/30 dark:border-white/5 dark:bg-black/20 see-through:bg-white/90 dark:see-through:bg-zinc-900/90">
      <div data-tauri-drag-region className="h-11 shrink-0" />
      <div className="space-y-2 px-3">
        <button
          type="button"
          className="flex h-9 w-full items-center justify-center gap-2 rounded-xl bg-gradient-to-b from-blue-500 to-indigo-600 text-sm font-medium text-white shadow-md shadow-indigo-900/25 transition hover:from-blue-400 hover:to-indigo-500"
          onClick={() => {
            show("chat");
            void createConversation();
          }}
        >
          <Plus size={16} /> New conversation
        </button>
        <div className="space-y-1.5 rounded-xl border border-black/5 bg-white/40 p-2 dark:border-white/5 dark:bg-white/[0.03]">
          <div className="px-1 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">New conversations use</div>
          <NewConversationProfile />
          <div className="flex gap-1.5">
            <Select compact aria-label="Provider for new conversations" className="flex-1" value={provider} onChange={(event) => {
              const next = PROVIDER_KINDS.find((kind) => kind === event.target.value);
              if (next) void setProvider(next);
            }}>
              {PROVIDER_KINDS.map((kind) => (
                <option key={kind} value={kind}>
                  {providerLabel[kind]}
                </option>
              ))}
            </Select>
            {models.length > 0 && (
              <Select compact aria-label="Model for new conversations" className="flex-1" value={model ?? ""} onChange={(event) => setModel(event.target.value || null)}>
                <option value="">Default model</option>
                {models.map((option) => (
                  <option key={option.id} value={option.id}>
                    {option.displayName}
                    {option.isDefault ? " (default)" : ""}
                  </option>
                ))}
              </Select>
            )}
          </div>
          {cliLabel[provider] && (
            <TextAction className="flex w-full items-center justify-start gap-1.5 text-left text-blue-600 dark:text-blue-300" onClick={() => void loadSessions()}>
              <RotateCcw size={12} className="shrink-0" /> Continue a {cliLabel[provider]} session…
            </TextAction>
          )}
        </div>
        <SessionPicker />
      </div>
      <div className="mt-3 px-4 pb-1 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">Recent</div>
      <nav className="flex-1 space-y-0.5 overflow-y-auto px-2 pb-2">
        {conversations.length === 0 && <p className="px-2 py-1 text-xs text-zinc-500">No conversations yet.</p>}
        {conversations.map((conversation) => (
          <ConversationRow
            key={conversation.id}
            conversation={conversation}
            active={conversation.id === activeId && view === "chat"}
            onOpen={() => {
              show("chat");
              void open(conversation.id);
            }}
          />
        ))}
      </nav>
      <div className="flex gap-1 border-t border-black/5 p-2 dark:border-white/5">
        <SidebarLink icon={Settings} label="Settings" active={view === "settings"} onClick={() => show(view === "settings" ? "chat" : "settings")} />
        <SidebarLink icon={UserRound} label="Profiles" active={view === "profiles"} onClick={() => show(view === "profiles" ? "chat" : "profiles")} />
      </div>
    </aside>
  );
}

type SidebarLinkProps = { icon: typeof Settings; label: string; active: boolean; onClick: () => void };

function SidebarLink({ icon: Icon, label, active, onClick }: SidebarLinkProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cx(
        "flex flex-1 items-center justify-center gap-1.5 rounded-lg py-1.5 text-xs font-medium transition",
        active ? "bg-black/10 text-zinc-900 dark:bg-white/10 dark:text-white" : "text-zinc-600 hover:bg-black/5 dark:text-zinc-400 dark:hover:bg-white/5",
      )}
    >
      <Icon size={14} /> {label}
    </button>
  );
}

function relativeTime(epochMs: number): string {
  const minutes = Math.round((Date.now() - epochMs) / 60_000);
  if (minutes < 1) return "now";
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours}h`;
  return `${Math.round(hours / 24)}d`;
}

type ConversationRowProps = { conversation: Conversation; active: boolean; onOpen: () => void };

function ConversationRow({ conversation, active, onOpen }: ConversationRowProps) {
  const deleteConversation = useChat((s) => s.deleteConversation);
  const [confirming, setConfirming] = useState(false);
  const keepsHistory = conversation.provider !== "fixture";

  if (confirming) {
    return (
      <div className="space-y-1.5 rounded-xl border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs">
        <p className="font-medium">Delete “{conversation.title}”?</p>
        {keepsHistory && <p className="text-zinc-500">{providerLabel[conversation.provider]} keeps its own copy of the session.</p>}
        <div className="flex gap-1.5">
          <button type="button" className="rounded-md bg-red-600 px-2 py-0.5 font-medium text-white" onClick={() => void deleteConversation(conversation.id)}>
            Delete
          </button>
          <button type="button" className="rounded-md px-2 py-0.5 hover:bg-black/5 dark:hover:bg-white/10" onClick={() => setConfirming(false)}>
            Keep
          </button>
        </div>
      </div>
    );
  }
  return (
    <div
      className={cx(
        "group flex items-center rounded-lg transition",
        active ? "bg-black/[0.07] dark:bg-white/10" : "hover:bg-black/[0.04] dark:hover:bg-white/5",
      )}
    >
      <button type="button" onClick={onOpen} className="flex min-w-0 flex-1 items-center gap-2 px-2.5 py-2 text-left">
        <MessageSquare size={14} className="shrink-0 text-zinc-400" />
        <span className="min-w-0 flex-1 truncate text-[13px]">{conversation.title}</span>
        <span className="shrink-0 text-[11px] text-zinc-400 group-hover:hidden">{relativeTime(conversation.updatedAt)}</span>
      </button>
      <IconButton
        icon={Trash}
        label={`Delete ${conversation.title}`}
        size="sm"
        className="mr-1 hidden text-zinc-400 group-hover:grid hover:text-red-500"
        onClick={() => setConfirming(true)}
      />
    </div>
  );
}

function SessionPicker() {
  const sessions = useChat((s) => s.sessions);
  const importSession = useChat((s) => s.importSession);
  const closeSessions = useChat((s) => s.closeSessions);
  if (sessions === null) return null;
  return (
    <div className="max-h-64 overflow-y-auto rounded-xl border border-black/5 bg-white/60 text-xs dark:border-white/10 dark:bg-white/[0.04]">
      <div className="flex items-center justify-between px-2.5 py-1.5 text-zinc-500">
        <span>{sessions.length === 0 ? "No sessions found" : "Pick a session to continue"}</span>
        <IconButton icon={X} label="Close" size="sm" onClick={closeSessions} />
      </div>
      {sessions.map((session) => (
        <button
          type="button"
          key={session.id}
          className="block w-full px-2.5 py-1.5 text-left hover:bg-black/5 dark:hover:bg-white/5"
          onClick={() => void importSession(session)}
        >
          <span className="block truncate font-medium">{session.title}</span>
          <span className="block truncate text-zinc-500">
            {new Date(session.updatedAt).toLocaleString()} · {session.cwd}
          </span>
        </button>
      ))}
    </div>
  );
}
