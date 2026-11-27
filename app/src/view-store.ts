import { create } from "zustand";

/** What fills the main area next to the sidebar. */
export type View = "chat" | "settings" | "profiles";

const SIDEBAR_KEY = "sidebarOpen";

function savedSidebarOpen(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_KEY) !== "false";
  } catch {
    return true;
  }
}

type ViewState = {
  view: View;
  show: (view: View) => void;
  /** Collapsing the sidebar lets the window shrink to a slim chat strip. */
  sidebarOpen: boolean;
  toggleSidebar: () => void;
};

export const useView = create<ViewState>()((set, get) => ({
  view: "chat",
  show: (view) => set({ view }),
  sidebarOpen: savedSidebarOpen(),
  toggleSidebar: () => {
    const sidebarOpen = !get().sidebarOpen;
    set({ sidebarOpen });
    try {
      localStorage.setItem(SIDEBAR_KEY, String(sidebarOpen));
    } catch {
      // Remembering the choice is a convenience; the toggle still works.
    }
  },
}));
