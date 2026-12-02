import type { ProviderKind, RecordingSource, SpeechModel, Theme, TranscriptionLanguage } from "./bindings";

export const providerLabel: Record<ProviderKind, string> = {
  codex: "Codex",
  claude: "Claude",
  fixture: "Fixture (offline test)",
};

export const sourceLabel: Record<RecordingSource, string> = { both: "Mic + system", system: "System audio", microphone: "Microphone" };

export const languageLabel: Record<TranscriptionLanguage, string> = { auto: "Detect language", en: "English", uk: "Ukrainian", pl: "Polish" };

export const speechModelLabel: Record<SpeechModel, string> = {
  tiny: "Tiny (fastest)",
  base: "Base (fast)",
  small: "Small",
  medium: "Medium (accurate, slower)",
};

export const themeLabel: Record<Theme, string> = { system: "Match macOS", light: "Light", dark: "Dark" };
