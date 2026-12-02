import type { ProviderKind, RecordingSource, ResponseEffort, SpeechModel, Theme, TranscriptionLanguage } from "./bindings";

export const providerLabel: Record<ProviderKind, string> = {
  codex: "Codex",
  claude: "Claude",
  fixture: "Fixture (offline test)",
};

/** The provider's own client, whose sessions this app can continue and refresh from. */
export const cliLabel: Partial<Record<ProviderKind, string>> = { codex: "Codex CLI", claude: "Claude Code" };

export const sourceLabel: Record<RecordingSource, string> = { both: "Mic + system", system: "System audio", microphone: "Microphone" };

export const languageLabel: Record<TranscriptionLanguage, string> = { auto: "Detect language", en: "English", uk: "Ukrainian", pl: "Polish" };

export const speechModelLabel: Record<SpeechModel, string> = {
  tiny: "Tiny (fastest)",
  base: "Base (fast)",
  small: "Small",
  medium: "Medium (accurate, slower)",
  largeTurbo: "Large v3 Turbo (most accurate)",
};

export const themeLabel: Record<Theme, string> = { system: "Match macOS", light: "Light", dark: "Dark" };

export const effortLabel: Record<ResponseEffort, string> = {
  low: "Fast",
  medium: "Balanced",
  high: "Thorough (slowest)",
};
