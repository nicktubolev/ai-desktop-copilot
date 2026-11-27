const MODIFIER_CODES = new Set(["MetaLeft", "MetaRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "ControlLeft", "ControlRight", "CapsLock", "Fn"]);

type KeyPress = Pick<KeyboardEvent, "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">;

/** Turns a key press into a Tauri accelerator, or `null` while only modifiers are held. */
export function acceleratorFrom(press: KeyPress): string | null {
  if (MODIFIER_CODES.has(press.code)) return null;
  const modifiers = [
    press.metaKey && "CommandOrControl",
    press.ctrlKey && "Control",
    press.altKey && "Alt",
    press.shiftKey && "Shift",
  ].filter((part) => part !== false);
  return [...modifiers, press.code].join("+");
}

const SYMBOLS: Record<string, string> = { CommandOrControl: "⌘", Command: "⌘", Control: "⌃", Alt: "⌥", Option: "⌥", Shift: "⇧" };

/** Formats an accelerator the way macOS menus show it, for example `⌘⇧S`. */
export function displayAccelerator(accelerator: string): string {
  return accelerator
    .split("+")
    .map((part) => SYMBOLS[part] ?? part.replace(/^Key|^Digit/, ""))
    .join("");
}
