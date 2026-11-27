import type { ProviderKind } from "./bindings";

export const providerLabel: Record<ProviderKind, string> = {
  codex: "Codex",
  claude: "Claude",
  fixture: "Fixture (offline test)",
};
