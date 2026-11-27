import { FilePlus, FileText, Plus, UserRound, X } from "lucide-react";
import { useEffect, useState } from "react";
import { PROVIDER_KINDS, type Profile } from "./bindings";
import { useChat } from "./chat-store";
import { providerLabel } from "./labels";
import { useProfiles } from "./profiles-store";
import { Card, cx, IconButton, Pill, Row, Select } from "./ui";
import { useView } from "./view-store";

const EDIT_PROFILES = "__edit__";
const fieldClass =
  "block w-full rounded-xl border border-black/10 bg-white/60 px-3 py-2 text-[13px] outline-none placeholder:text-zinc-400 focus:ring-2 focus:ring-blue-500/40 dark:border-white/10 dark:bg-black/20";

/** Picks the profile that new conversations start with. */
export function NewConversationProfile() {
  const profiles = useProfiles((s) => s.profiles);
  const edit = useProfiles((s) => s.edit);
  const newProfileId = useChat((s) => s.newProfileId);
  const chooseNewProfile = useChat((s) => s.chooseNewProfile);
  return (
    <Select
      compact
      aria-label="Profile for new conversations"
      className="w-full"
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
    </Select>
  );
}

/** Switches the open conversation's profile, which changes what later turns may quote. */
export function ConversationProfilePicker({ profileId }: { profileId: string | null }) {
  const profiles = useProfiles((s) => s.profiles);
  const setConversationProfile = useChat((s) => s.setConversationProfile);
  return (
    <span className="inline-flex items-center gap-1" title="Standing instructions and documents used by later turns">
      <UserRound size={13} className="text-zinc-500" />
      <Select compact aria-label="Conversation profile" value={profileId ?? ""} onChange={(event) => void setConversationProfile(event.target.value || null)}>
        <option value="">No profile</option>
        {profiles.map((profile) => (
          <option key={profile.id} value={profile.id}>
            {profile.name}
          </option>
        ))}
      </Select>
    </span>
  );
}

export function ProfileEditor() {
  const profiles = useProfiles((s) => s.profiles);
  const editing = useProfiles((s) => s.editing);
  const edit = useProfiles((s) => s.edit);
  const create = useProfiles((s) => s.create);
  const [newName, setNewName] = useState("");
  const first = profiles[0];
  useEffect(() => {
    if (!editing && first) void edit(first);
  }, [editing, first, edit]);

  return (
    <section className="flex-1 overflow-y-auto">
      <div className="mx-auto max-w-lg space-y-6 px-5 pt-2 pb-10">
        <div className="flex items-center justify-between">
          <h1 className="text-xl font-semibold text-zinc-900 dark:text-white">Profiles</h1>
          <Pill onClick={() => useView.getState().show("chat")}>Done</Pill>
        </div>
        <p className="text-[13px] leading-relaxed text-zinc-500">
          A profile adds standing instructions, a document library and a project to every turn of the conversations that use it. Only
          excerpts that match each question are sent.
        </p>
        <div className="flex flex-wrap items-center gap-1.5">
          {profiles.map((profile) => (
            <Pill key={profile.id} active={profile.id === editing?.id} onClick={() => void edit(profile)}>
              {profile.name}
            </Pill>
          ))}
          <form
            className="flex items-center gap-1"
            onSubmit={(event) => {
              event.preventDefault();
              if (!newName.trim()) return;
              void create(newName);
              setNewName("");
            }}
          >
            <input
              className="h-7 w-36 rounded-full border border-black/10 bg-white/60 px-3 text-xs outline-none focus:ring-2 focus:ring-blue-500/40 dark:border-white/10 dark:bg-black/20"
              placeholder="New profile name"
              value={newName}
              onChange={(event) => setNewName(event.target.value)}
            />
            <IconButton icon={Plus} label="Add profile" size="sm" type="submit" disabled={!newName.trim()} />
          </form>
        </div>
        {editing ? <ProfileForm key={editing.id} profile={editing} /> : <p className="text-[13px] text-zinc-500">Pick a profile above, or create one.</p>}
      </div>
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
    <div className="space-y-6">
      <Card title="Profile">
        <Row label="Name">
          <input className={fieldClass} value={draft.name} onChange={(event) => setDraft({ ...draft, name: event.target.value })} />
        </Row>
        <Row label="Instructions and response style" hint="Sent with every turn of conversations using this profile.">
          <textarea
            className={cx(fieldClass, "min-h-24 resize-y")}
            value={draft.instructions}
            onChange={(event) => setDraft({ ...draft, instructions: event.target.value })}
          />
        </Row>
        <Row
          label="Project"
          control={
            <Select compact aria-label="Project" value={draft.projectId ?? ""} onChange={(event) => setDraft({ ...draft, projectId: event.target.value || null })}>
              <option value="">None</option>
              {projects.map((project) => (
                <option key={project.id} value={project.id}>
                  {project.name}
                </option>
              ))}
            </Select>
          }
        />
        <Row
          label="Provider for new conversations"
          control={
            <Select
              compact
              aria-label="Provider for new conversations"
              value={draft.provider ?? ""}
              onChange={(event) => setDraft({ ...draft, provider: PROVIDER_KINDS.find((kind) => kind === event.target.value) ?? null })}
            >
              <option value="">Keep current</option>
              {PROVIDER_KINDS.map((kind) => (
                <option key={kind} value={kind}>
                  {providerLabel[kind]}
                </option>
              ))}
            </Select>
          }
        />
        <Row
          label="Model id"
          control={
            <input
              className="h-7 w-36 rounded-full border border-black/10 bg-white/60 px-3 text-xs outline-none focus:ring-2 focus:ring-blue-500/40 dark:border-white/10 dark:bg-black/20"
              placeholder="Default"
              value={draft.model ?? ""}
              onChange={(event) => setDraft({ ...draft, model: event.target.value.trim() || null })}
            />
          }
        />
      </Card>
      <div className="flex items-center gap-2">
        <button
          type="button"
          className="h-8 rounded-full bg-gradient-to-b from-blue-500 to-indigo-600 px-4 text-[13px] font-medium text-white shadow-md disabled:opacity-35"
          disabled={!changed}
          onClick={() => void save(draft)}
        >
          Save changes
        </button>
        <span className="flex-1" />
        {confirmingDelete ? (
          <>
            <Pill className="border-red-500/40 bg-red-500/10 text-red-700 dark:text-red-200" onClick={() => void remove(profile.id)}>
              Delete profile and its index
            </Pill>
            <Pill onClick={() => setConfirmingDelete(false)}>Keep</Pill>
          </>
        ) : (
          <Pill className="text-red-600 dark:text-red-300" onClick={() => setConfirmingDelete(true)}>
            Delete…
          </Pill>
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
    <Card title="Documents">
      <Row
        label="Library"
        hint="Text is extracted on this Mac; your original files are never changed."
        control={
          <Pill icon={FilePlus} onClick={() => void addDocuments()}>
            Add…
          </Pill>
        }
      />
      {documents.length === 0 && <div className="px-4 py-3 text-xs text-zinc-500">No documents yet.</div>}
      {documents.map((document) => (
        <div key={document.id} className="flex items-center gap-2 px-4 py-2 text-[13px]">
          <FileText size={14} className="shrink-0 text-blue-500" />
          <span className="min-w-0 flex-1 truncate" title={document.path}>
            {document.path.split("/").at(-1)}
          </span>
          <IconButton icon={X} label="Remove document" size="sm" onClick={() => void removeDocument(document.id)} />
        </div>
      ))}
    </Card>
  );
}
