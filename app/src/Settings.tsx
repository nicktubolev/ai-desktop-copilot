import { Download } from "lucide-react";
import { useEffect, useState, type KeyboardEvent } from "react";
import {
  commands,
  MAX_VOCABULARY_CHARS,
  MIN_WINDOW_OPACITY,
  RECORDING_SOURCES,
  RESPONSE_EFFORTS,
  SPEECH_MODELS,
  THEMES,
  TRANSCRIPTION_LANGUAGES,
  type ShortcutAction,
  type ShortcutStatus,
} from "./bindings";
import { effortLabel, languageLabel, sourceLabel, speechModelLabel, themeLabel } from "./labels";
import { useRecording } from "./recording-store";
import { useSettings } from "./settings-store";
import { acceleratorFrom, displayAccelerator } from "./shortcut-keys";
import { Card, cx, Pill, Row, Select, Switch, TextAction } from "./ui";
import { useView } from "./view-store";

export function SettingsPage() {
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);
  const show = useView((s) => s.show);
  if (!settings) return null;
  return (
    <section className="flex-1 overflow-y-auto">
      <div className="mx-auto max-w-lg space-y-6 px-5 pt-2 pb-10">
        <div className="flex items-center justify-between">
          <h1 className="text-xl font-semibold text-zinc-900 dark:text-white">Settings</h1>
          <Pill onClick={() => show("chat")}>Done</Pill>
        </div>

        <Card title="Answers">
          <Row
            label="Response speed"
            hint="How long the model thinks before answering. Fast suits quick questions; Thorough suits hard problems."
            control={
              <Select compact aria-label="Response speed" value={settings.responseEffort} onChange={(event) => {
                const responseEffort = RESPONSE_EFFORTS.find((effort) => effort === event.target.value);
                if (responseEffort) void update({ responseEffort });
              }}>
                {RESPONSE_EFFORTS.map((effort) => (
                  <option key={effort} value={effort}>
                    {effortLabel[effort]}
                  </option>
                ))}
              </Select>
            }
          />
        </Card>

        <Card title="Screenshots">
          <Row
            label="Send screenshots right away"
            hint="⌘⇧S sends the full display to the provider. Turn off to review the image first."
            control={<Switch label="Send screenshots right away" checked={settings.autoSubmitScreenshots} onChange={(autoSubmitScreenshots) => void update({ autoSubmitScreenshots })} />}
          />
        </Card>

        <Card title="Recording and transcription">
          <Row
            label="Record"
            hint="Audio stays on this Mac; only the transcript is sent."
            control={
              <Select compact aria-label="Recording source" value={settings.recordingSource} onChange={(event) => {
                const recordingSource = RECORDING_SOURCES.find((source) => source === event.target.value);
                if (recordingSource) void update({ recordingSource });
              }}>
                {RECORDING_SOURCES.map((source) => (
                  <option key={source} value={source}>
                    {sourceLabel[source]}
                  </option>
                ))}
              </Select>
            }
          />
          <Row
            label="Space to record"
            hint="Press Space to start or stop recording while the copilot is focused. Typing and focused controls keep their usual behavior."
            control={<Switch label="Space to record" checked={settings.spaceToRecord} onChange={(spaceToRecord) => void update({ spaceToRecord })} />}
          />
          <Row
            label="Language"
            control={
              <Select compact aria-label="Transcription language" value={settings.transcriptionLanguage} onChange={(event) => {
                const transcriptionLanguage = TRANSCRIPTION_LANGUAGES.find((language) => language === event.target.value);
                if (transcriptionLanguage) void update({ transcriptionLanguage });
              }}>
                {TRANSCRIPTION_LANGUAGES.map((language) => (
                  <option key={language} value={language}>
                    {languageLabel[language]}
                  </option>
                ))}
              </Select>
            }
          />
          <SpeechModelRow />
          <Row
            label="Send transcripts right away"
            hint="Turn off to review the transcript in the input box first."
            control={<Switch label="Send transcripts right away" checked={settings.autoSubmitTranscripts} onChange={(autoSubmitTranscripts) => void update({ autoSubmitTranscripts })} />}
          />
          <Row label="Names and terms you often say" hint="Helps the transcription spell them correctly.">
            <VocabularyField saved={settings.transcriptionVocabulary} onSave={(transcriptionVocabulary) => void update({ transcriptionVocabulary })} />
          </Row>
        </Card>

        <Card title="Window">
          <Row
            label="Pin window"
            hint="Stays above other apps and on every desktop. To also float over full-screen apps, turn on Menu bar only."
            control={<Switch label="Pin window" checked={settings.alwaysOnTop} onChange={(alwaysOnTop) => void update({ alwaysOnTop })} />}
          />
          <Row
            label="Click-through"
            hint="Clicks and scrolling go to the app underneath while this window stays visible. Turn it off with its shortcut or from the menu bar icon."
            control={<Switch label="Click-through" checked={settings.clickThrough} onChange={(clickThrough) => void update({ clickThrough })} />}
          />
          <Row
            label="Hide from screen sharing"
            hint="⌘⇧H. Some sharing and recording apps may still show this window."
            control={<Switch label="Hide from screen sharing" checked={settings.hideFromScreenSharing} onChange={(hideFromScreenSharing) => void update({ hideFromScreenSharing })} />}
          />
          <Row
            label="Menu bar only"
            hint="Hides the Dock icon; the app stays in the menu bar and can float over full-screen apps."
            control={<Switch label="Menu bar only" checked={settings.menuBarOnly} onChange={(menuBarOnly) => void update({ menuBarOnly })} />}
          />
          <Row
            label="Theme"
            control={
              <Select compact aria-label="Theme" value={settings.theme} onChange={(event) => {
                const theme = THEMES.find((option) => option === event.target.value);
                if (theme) void update({ theme });
              }}>
                {THEMES.map((theme) => (
                  <option key={theme} value={theme}>
                    {themeLabel[theme]}
                  </option>
                ))}
              </Select>
            }
          />
          <Row label="Background opacity" control={<span className="text-xs text-zinc-500 tabular-nums">{settings.windowOpacity}%</span>}>
            <input
              type="range"
              aria-label="Background opacity"
              className="w-full accent-blue-500"
              min={MIN_WINDOW_OPACITY}
              max={100}
              value={settings.windowOpacity}
              onChange={(event) => void update({ windowOpacity: Number(event.target.value) })}
            />
          </Row>
        </Card>

        <ShortcutSettings />
      </div>
    </section>
  );
}

function SpeechModelRow() {
  const settings = useSettings((s) => s.settings);
  const update = useSettings((s) => s.update);
  const speech = useRecording((s) => s.speech);
  const downloading = useRecording((s) => s.downloading);
  const downloadModel = useRecording((s) => s.downloadModel);
  const refreshSpeech = useRecording((s) => s.refreshSpeech);
  if (!settings) return null;
  const hint = speech && !speech.whisperInstalled ? "Install whisper.cpp first: brew install whisper-cpp" : undefined;
  return (
    <Row
      label="Speech model"
      hint={hint}
      control={
        <Select compact aria-label="Speech model" value={settings.speechModel} onChange={(event) => {
          const speechModel = SPEECH_MODELS.find((model) => model === event.target.value);
          if (speechModel) void update({ speechModel }).then(() => refreshSpeech());
        }}>
          {SPEECH_MODELS.map((model) => (
            <option key={model} value={model}>
              {speechModelLabel[model]}
            </option>
          ))}
        </Select>
      }
    >
      {speech && !speech.modelInstalled && (
        <Pill icon={Download} disabled={downloading} onClick={() => void downloadModel()}>
          {downloading ? "Downloading…" : `Download model (${Math.round(speech.modelDownloadBytes / 1e6)} MB)`}
        </Pill>
      )}
    </Row>
  );
}

/** Saved on blur, so typing does not write settings on every keystroke. */
function VocabularyField({ saved, onSave }: { saved: string; onSave: (vocabulary: string) => void }) {
  const [draft, setDraft] = useState(saved);
  useEffect(() => setDraft(saved), [saved]);
  return (
    <textarea
      aria-label="Names and terms you often say"
      className="block min-h-14 w-full resize-none rounded-xl border border-black/10 bg-white/60 px-3 py-2 text-[13px] outline-none placeholder:text-zinc-400 focus:ring-2 focus:ring-blue-500/40 dark:border-white/10 dark:bg-black/20"
      maxLength={MAX_VOCABULARY_CHARS}
      placeholder="e.g. Tauri, Zustand, Kubernetes"
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => draft !== saved && onSave(draft)}
    />
  );
}

const actionLabel: Record<ShortcutAction, string> = {
  captureScreen: "Ask about the screen",
  toggleRecording: "Start or stop recording",
  toggleScreenShareHiding: "Hide from screen sharing",
  toggleClickThrough: "Click-through",
  newConversation: "New conversation",
  cancelTurn: "Cancel",
};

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

  function onKeyDown(action: ShortcutAction, event: KeyboardEvent) {
    event.preventDefault();
    if (event.key === "Escape") {
      setRecording(null);
      return;
    }
    const accelerator = acceleratorFrom(event.nativeEvent);
    if (accelerator) void rebind(action, accelerator);
  }

  return (
    <Card title="Shortcuts">
      {settings.shortcuts.map(({ action, accelerator }) => {
        const failure = statuses.find((status) => status.action === action)?.error;
        const listening = recording === action;
        return (
          <Row
            key={action}
            label={actionLabel[action]}
            hint={failure ? `macOS refused this shortcut: ${failure}` : undefined}
            control={
              <button
                type="button"
                className={cx(
                  "min-w-20 rounded-lg border px-2.5 py-1 text-center font-mono text-xs transition",
                  listening ? "border-blue-500 bg-blue-500/10 text-blue-600 dark:text-blue-300" : "border-black/10 bg-white/60 dark:border-white/10 dark:bg-white/5",
                  failure && "border-red-500/60",
                )}
                title="Click, then press the new shortcut (Esc cancels)"
                onClick={(event) => {
                  event.currentTarget.focus();
                  setRecording(action);
                }}
                onKeyDown={(event) => listening && onKeyDown(action, event)}
                onBlur={() => setRecording(null)}
              >
                {listening ? "Press keys…" : displayAccelerator(accelerator)}
              </button>
            }
          />
        );
      })}
      <div className="flex items-center justify-between px-4 py-2.5">
        <span className="text-xs text-red-600 dark:text-red-300">{problem}</span>
        <TextAction onClick={() => void update({ shortcuts: [] }).then(setProblem)}>Restore defaults</TextAction>
      </div>
    </Card>
  );
}
