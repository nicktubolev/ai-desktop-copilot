import { describe, expect, it } from "vitest";
import { acceleratorFrom, displayAccelerator } from "./shortcut-keys";

const press = (code: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
  code,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

describe("shortcut keys", () => {
  it("builds accelerators in a fixed modifier order", () => {
    expect(acceleratorFrom(press("KeyS", { shiftKey: true, metaKey: true }))).toBe("CommandOrControl+Shift+KeyS");
    expect(acceleratorFrom(press("Space", { altKey: true, ctrlKey: true }))).toBe("Control+Alt+Space");
  });

  it("waits while only modifiers are held", () => {
    expect(acceleratorFrom(press("ShiftLeft", { shiftKey: true }))).toBeNull();
  });

  it("shows accelerators with macOS symbols", () => {
    expect(displayAccelerator("CommandOrControl+Shift+KeyS")).toBe("⌘⇧S");
    expect(displayAccelerator("CommandOrControl+Shift+Space")).toBe("⌘⇧Space");
    expect(displayAccelerator("Alt+Digit4")).toBe("⌥4");
  });
});
