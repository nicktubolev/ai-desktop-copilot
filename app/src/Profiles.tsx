import { useEffect, useState } from "react";
import { PROVIDER_KINDS, type Profile } from "./bindings";
import { useChat } from "./chat-store";
import { providerLabel } from "./labels";
import { useProfiles } from "./profiles-store";
import { useView } from "./view-store";

const EDIT_PROFILES = "__edit__";
const selectClass = "rounded border border-neutral-300 bg-transparent px-1 dark:border-neutral-700";

/** Picks the profile that new conversations start with. */
export function NewConversationProfile() {
  const profiles = useProfiles((s) => s.profiles);
  const edit = useProfiles((s) => s.edit);
  const newProfileId = useChat((s) => s.newProfileId);
  const chooseNewProfile = useChat((s) => s.chooseNewProfile);
  return (
    <select
      aria-label="Profile for new conversations"
      className={`mx-2 mt-2 py-1 text-sm ${selectClass}`}
      value={newProfileId ?? ""}
      onChange={(event) => {
        const value = event.target.value;
        if (value === EDIT_PROFILES) {
          void edit(profiles.find((profile) => profile.id === newProfileId) ?? null).then(() => useView.getState().show("profiles"));
          return;
        }
        void chooseNewProfile(profiles.find((profile) => profile.id === value) ?? null);
      }}
    >
      <option value="">No profile</option>
      {profiles.map((profile) => (
        <option key={profile.id} value={profile.id}>
          {profile.name}
        </option>
      ))}
      <option value={EDIT_PROFILES}>Edit profiles…</option>
    </select>
  );
}

/** Switches the open conversation's profile, which changes what later turns may quote. */
export function ConversationProfilePicker({ profileId }: { profileId: string | null }) {
  const profiles = useProfiles((s) => s.profiles);
  const setConversationProfile = useChat((s) => s.setConversationProfile);
  return (
    <select
      aria-label="Conversation profile"
      title="Standing instructions and documents used by later turns"
      className={selectClass}
      value={profileId ?? ""}
      onChange={(event) => void setConversationProfile(event.target.value || null)}
    >
      <option value="">No profile</option>
      {profiles.map((profile) => (
        <option key={profile.id} value={profile.id}>
          {profile.name}
        </option>
      ))}
    </select>
  );
}

export function ProfileEditor() {
  const profiles = useProfiles((s) => s.profiles);
  const editing = useProfiles((s) => s.editing);
  const edit = useProfiles((s) => s.edit);
  const create = useProfiles((s) => s.create);
  const [newName, setNewName] = useState("");

  return (
    <section className="flex-1 overflow-y-auto p-4 text-sm">
      <div className="mb-3 flex items-center justify-between">
        <h2 className="font-medium">Profiles</h2>
        <button className="rounded border px-2 py-0.5 text-xs" onClick={() => useView.getState().show("chat")}>
          Done
        </button>
      </div>
      <p className="mb-3 text-xs text-neutral-500">
        A profile adds standing instructions, a document library and a project to every turn of the conversations that use it.
        Only excerpts matching each question are sent.
      </p>
      <div className="mb-4 flex flex-wrap gap-2">
        {profiles.map((profile) => (
          <button
            key={profile.id}
            className={`rounded border px-2 py-0.5 ${profile.id === editing?.id ? "bg-neutral-100 dark:bg-neutral-800" : ""}`}
            onClick={() => void edit(profile)}
          >
            {profile.name}
          </button>
        ))}
        <form
          className="flex gap-1"
          onSubmit={(event) => {
            event.preventDefault();
            if (!newName.trim()) return;
            void create(newName);
            setNewName("");
          }}
        >
          <input
            className="w-32 rounded border border-neutral-300 bg-transparent px-1 dark:border-neutral-700"
            placeholder="New profile name"
            value={newName}
            onChange={(event) => setNewName(event.target.value)}
          />
          <button className="rounded border px-2" disabled={!newName.trim()}>
            Add
          </button>
        </form>
      </div>
      {editing && <ProfileForm key={editing.id} profile={editing} />}
    </section>
  );
}

function ProfileForm({ profile }: { profile: Profile }) {
  const save = useProfiles((s) => s.save);
  const remove = useProfiles((s) => s.remove);
  const projects = useChat((s) => s.projects);
  const [draft, setDraft] = useState(profile);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  useEffect(() => setDraft(profile), [profile]);
  const changed = JSON.stringify(draft) !== JSON.stringify(profile);

  return (
    <div className="space-y-3">
      <label className="block">
        <span className="text-xs text-neutral-500">Name</span>
        <input
          className="block w-full rounded border border-neutral-300 bg-transparent px-2 py-1 dark:border-neutral-700"
          value={draft.name}
          onChange={(event) => setDraft({ ...draft, name: event.target.value })}
        />
      </label>
      <label className="block">
        <span className="text-xs text-neutral-500">Instructions and response style, sent with every turn</span>
        <textarea
          className="block min-h-24 w-full rounded border border-neutral-300 bg-transparent p-2 dark:border-neutral-700"
          value={draft.instructions}
          onChange={(event) => setDraft({ ...draft, instructions: event.target.value })}
        />
      </label>
      <div className="flex flex-wrap gap-3">
        <label className="text-xs">
          <span className="block text-neutral-500">Project</span>
          <select
            className={selectClass}
            value={draft.projectId ?? ""}
            onChange={(event) => setDraft({ ...draft, projectId: event.target.value || null })}
          >
            <option value="">None</option>
            {projects.map((project) => (
              <option key={project.id} value={project.id}>
                {project.name}
              </option>
            ))}
          </select>
        </label>
        <label className="text-xs">
          <span className="block text-neutral-500">Provider for new conversations</span>
          <select
            className={selectClass}
            value={draft.provider ?? ""}
            onChange={(event) => setDraft({ ...draft, provider: PROVIDER_KINDS.find((kind) => kind === event.target.value) ?? null })}
          >
            <option value="">Keep current</option>
            {PROVIDER_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {providerLabel[kind]}
              </option>
            ))}
          </select>
        </label>
        <label className="text-xs">
          <span className="block text-neutral-500">Model id</span>
          <input
            className="w-32 rounded border border-neutral-300 bg-transparent px-1 dark:border-neutral-700"
            placeholder="Default"
            value={draft.model ?? ""}
            onChange={(event) => setDraft({ ...draft, model: event.target.value.trim() || null })}
          />
        </label>
      </div>
      <div className="flex gap-2">
        <button className="rounded bg-blue-600 px-3 py-1 text-white disabled:opacity-40" disabled={!changed} onClick={() => void save(draft)}>
          Save
        </button>
        {confirmingDelete ? (
          <>
            <button className="rounded bg-red-600 px-3 py-1 text-white" onClick={() => void remove(profile.id)}>
              Delete profile and its document index
            </button>
            <button className="rounded border px-3 py-1" onClick={() => setConfirmingDelete(false)}>
              Keep
            </button>
          </>
        ) : (
          <button className="rounded border px-3 py-1 text-red-600" onClick={() => setConfirmingDelete(true)}>
            Delete…
          </button>
        )}
      </div>
      <ProfileDocuments />
    </div>
  );
}

function ProfileDocuments() {
  const documents = useProfiles((s) => s.documents);
  const addDocuments = useProfiles((s) => s.addDocuments);
  const removeDocument = useProfiles((s) => s.removeDocument);
  return (
    <div>
      <div className="mb-1 flex items-center justify-between">
        <span className="text-xs text-neutral-500">Documents (text extracted locally; originals are never changed)</span>
        <button className="rounded border px-2 py-0.5 text-xs" onClick={() => void addDocuments()}>
          Add documents…
        </button>
      </div>
      {documents.length === 0 && <p className="text-xs text-neutral-500">No documents yet.</p>}
      <ul className="space-y-1">
        {documents.map((document) => (
          <li key={document.id} className="flex items-center justify-between rounded border border-neutral-200 px-2 py-1 text-xs dark:border-neutral-800">
            <span className="truncate" title={document.path}>
              📄 {document.path.split("/").at(-1)}
            </span>
            <button aria-label="Remove document" className="px-1 text-neutral-400 hover:text-red-600" onClick={() => void removeDocument(document.id)}>
              ✕
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
