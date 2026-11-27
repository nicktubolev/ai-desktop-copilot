import { create } from "zustand";

/** What fills the main area next to the sidebar. */
export type View = "chat" | "settings" | "profiles";

export const useView = create<{ view: View; show: (view: View) => void }>()((set) => ({
  view: "chat",
  show: (view) => set({ view }),
}));
