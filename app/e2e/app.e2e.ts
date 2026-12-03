import { expect, test, type Page } from "@playwright/test";

const input = (page: Page) => page.getByPlaceholder(/Ask/);
const send = (page: Page) => page.getByRole("button", { name: "Send (Enter)" });

async function open(page: Page, query = "") {
  await page.goto(`/?${query}`);
  await expect(page.getByLabel("Settings").first()).toBeVisible();
}

/** Sets fields on the mock backend's in-memory database. */
async function mockDb(page: Page, fields: Record<string, unknown>) {
  await page.evaluate((patch) => Object.assign(window.__mock.db, patch), fields);
}

test.describe("chat", () => {
  test("the first message creates a conversation and streams the answer", async ({ page }) => {
    await open(page, "seed=none&sidebar=1");
    await expect(page.getByText("What can I help with?")).toBeVisible();
    await input(page).fill("Explain closures");
    await input(page).press("Enter");

    await expect(page.getByText("Mock answer to: Explain closures")).toBeVisible();
    await expect(input(page)).toHaveValue("");
    await expect(page.getByRole("navigation").getByText("Explain closures")).toBeVisible();
    await expect(page.locator("header").getByText("Explain closures")).toBeVisible();
  });

  test("Shift+Enter adds a line instead of sending", async ({ page }) => {
    await open(page, "seed=none");
    await input(page).fill("line one");
    await input(page).press("Shift+Enter");
    await input(page).pressSequentially("line two");
    await expect(input(page)).toHaveValue("line one\nline two");
    await expect(page.getByText("What can I help with?")).toBeVisible();
  });

  test("send is disabled for an empty message", async ({ page }) => {
    await open(page, "seed=none");
    await expect(send(page)).toBeDisabled();
    await input(page).fill("   ");
    await expect(send(page)).toBeDisabled();
  });

  test("stopping an answer keeps the partial reply and marks it stopped", async ({ page }) => {
    await open(page, "seed=none");
    await input(page).fill(`Tell me ${"a lot of things ".repeat(30)}`);
    await input(page).press("Enter");
    await page.getByRole("button", { name: "Stop the answer (⌘⇧X)" }).click();
    await expect(page.getByText("Stopped")).toBeVisible();
    await expect(send(page)).toBeVisible();
  });

  test("a failed answer offers Send again, which retries", async ({ page }) => {
    await open(page, "seed=none");
    await input(page).fill("please [fail]");
    await input(page).press("Enter");
    await expect(page.getByText("Failed", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Send again" }).click();
    await expect(page.getByText("Failed", { exact: true })).toHaveCount(2);
  });

  test("switching conversations shows each one's messages", async ({ page }) => {
    await open(page, "sidebar=1");
    await expect(page.getByText("What are the ways to define a variable in JavaScript?")).toBeVisible();
    await page.getByRole("navigation").getByText("Quicksort complexity").click();
    await expect(page.getByText("What can I help with?")).toBeVisible();
    await expect(page.getByText("What are the ways to define a variable in JavaScript?")).toHaveCount(0);
  });

  test("copying an answer puts its text on the clipboard", async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await open(page);
    const answer = page.getByText("In JavaScript you declare variables with three keywords:");
    await answer.hover();
    await page.getByRole("button", { name: "Copy" }).last().click();
    await expect(page.getByRole("button", { name: "Copied" })).toBeVisible();
    expect(await page.evaluate(() => navigator.clipboard.readText())).toContain("three keywords");
  });
});

test.describe("sidebar", () => {
  test("new conversation opens an empty chat", async ({ page }) => {
    await open(page, "sidebar=1");
    await page.getByRole("button", { name: "New conversation" }).click();
    await expect(page.getByText("What can I help with?")).toBeVisible();
    await expect(page.getByRole("navigation").getByText("New conversation")).toHaveCount(1);
  });

  test("deleting asks first and then removes the conversation", async ({ page }) => {
    await open(page, "sidebar=1");
    const row = page.getByRole("navigation").getByText("Standup notes");
    await row.hover();
    await page.getByRole("button", { name: "Delete Standup notes" }).click();
    await expect(page.getByText("Codex keeps its own copy of the session.")).toBeVisible();
    await page.getByRole("button", { name: "Delete", exact: true }).click();
    await expect(row).toHaveCount(0);
  });

  test("the sidebar toggle hides and shows it", async ({ page }) => {
    await open(page, "sidebar=1");
    await page.getByRole("button", { name: "Hide sidebar" }).click();
    await expect(page.getByRole("navigation")).toHaveCount(0);
    await page.getByRole("button", { name: "Show sidebar" }).click();
    await expect(page.getByRole("navigation")).toBeVisible();
  });

  test("continuing a CLI session imports it as a conversation", async ({ page }) => {
    await open(page, "sidebar=1");
    await page.getByRole("button", { name: "Continue a Codex CLI session…" }).click();
    await page.getByRole("button", { name: /Fix the parser/ }).click();
    await expect(page.locator("header").getByText("Fix the parser")).toBeVisible();
  });
});

test("a Claude Code session can be continued", async ({ page }) => {
  await open(page, "sidebar=1");
  await page.getByLabel("Provider for new conversations").selectOption("claude");
  await page.getByRole("button", { name: "Continue a Claude Code session…" }).click();
  await page.getByRole("button", { name: /Release planning/ }).click();
  await expect(page.locator("header").getByText("Release planning")).toBeVisible();
  await expect(page.getByText("Earlier answer from the CLI")).toBeVisible();
  await expect(page.getByText("From Claude Code").first()).toBeVisible();
  await expect(page.getByRole("button", { name: /Refresh from Claude Code/ })).toBeVisible();
});

test.describe("attachments", () => {
  test("a screenshot is sent right away by default", async ({ page }) => {
    await open(page, "seed=none");
    await page.getByRole("button", { name: "Ask about the screen (⌘⇧S)" }).click();
    await expect(page.getByAltText("Screenshot 1512×982")).toBeVisible();
    await expect(page.getByText(/Mock answer to: Identify the task/)).toBeVisible();
  });

  test("with auto-send off a screenshot waits as a removable draft", async ({ page }) => {
    await open(page, "seed=none&view=settings");
    await page.getByRole("switch", { name: "Send screenshots right away" }).click();
    await page.getByRole("button", { name: "Done" }).click();
    await page.getByRole("button", { name: "Ask about the screen (⌘⇧S)" }).click();
    await expect(page.getByAltText("Screenshot 1512×982")).toBeVisible();
    await expect(send(page)).toBeEnabled();
    await page.getByRole("button", { name: "Remove screenshot" }).click();
    await expect(page.getByAltText("Screenshot 1512×982")).toHaveCount(0);
  });

  test("documents attach as chips and refused files explain why", async ({ page }) => {
    await open(page, "seed=none");
    await mockDb(page, { dialog: ["/Users/me/spec.pdf", "/Users/me/.env"] });
    await page.getByRole("button", { name: "Attach documents (text, code, PDF, DOCX)" }).click();
    await expect(page.getByText("spec.pdf")).toBeVisible();
    await expect(page.getByText(/looks like a secret/)).toBeVisible();
    await expect(send(page)).toBeDisabled();
    await input(page).fill("Summarize the spec");
    await input(page).press("Enter");
    await expect(page.getByText("Mock answer to: Summarize the spec")).toBeVisible();
  });
});

test.describe("recording", () => {
  test("record, stop, and the transcript is sent", async ({ page }) => {
    await open(page, "seed=none");
    await page.getByRole("button", { name: "Record and transcribe (⌘⇧Space)" }).click();
    await expect(page.getByText("Listening")).toBeVisible();
    await page.getByRole("button", { name: "Stop and transcribe (⌘⇧Space)" }).first().click();
    await expect(page.getByText("Mock answer to: What is a closure in JavaScript?")).toBeVisible();
    await expect(page.getByText("Listening")).toHaveCount(0);
  });

  test("Space toggles recording only when enabled and outside controls", async ({ page }) => {
    await open(page, "seed=none&view=settings");
    const toggle = page.getByRole("switch", { name: "Space to record" });
    await expect(toggle).toHaveAttribute("aria-checked", "false");
    await toggle.focus();
    await page.keyboard.press("Space");
    await expect(toggle).toHaveAttribute("aria-checked", "true");
    await page.getByRole("button", { name: "Done" }).click();
    await input(page).fill("two");
    await input(page).press("End");
    await input(page).press("Space");
    await expect(input(page)).toHaveValue("two ");
    await page.getByText("What can I help with?").click();
    await page.keyboard.press("Shift+Space");
    await expect(page.getByText("Listening")).toHaveCount(0);
    await page.keyboard.down("Space");
    await expect(page.getByText("Listening")).toBeVisible();
    await page.keyboard.down("Space");
    await page.keyboard.up("Space");
    await expect(page.getByText("Listening")).toBeVisible();
    await page.keyboard.press("Space");
    await expect(page.getByText("Mock answer to: What is a closure in JavaScript?")).toBeVisible();
  });

  test("discarding a recording sends nothing", async ({ page }) => {
    await open(page, "seed=none");
    await page.getByRole("button", { name: "Record and transcribe (⌘⇧Space)" }).click();
    await page.getByRole("button", { name: "Discard recording (⌘⇧X)" }).click();
    await expect(page.getByText("Listening")).toHaveCount(0);
    await expect(page.getByText(/Mock answer/)).toHaveCount(0);
  });

  test("the source pill cycles through sources", async ({ page }) => {
    await open(page);
    const pill = page.getByRole("button", { name: "Mic + system" });
    await pill.click();
    await expect(page.getByRole("button", { name: "System audio" })).toBeVisible();
    await page.getByRole("button", { name: "System audio" }).click();
    await expect(page.getByRole("button", { name: "Microphone" })).toBeVisible();
  });
});

test.describe("settings", () => {
  test("switches save immediately", async ({ page }) => {
    await open(page, "view=settings");
    const pin = page.getByRole("switch", { name: "Pin window" });
    await expect(pin).toHaveAttribute("aria-checked", "true");
    await pin.click();
    await expect(pin).toHaveAttribute("aria-checked", "false");
    expect(await page.evaluate(() => window.__mock.db.settings.alwaysOnTop)).toBe(false);
  });

  test("a shortcut can be re-recorded, and duplicates are refused", async ({ page }) => {
    await open(page, "view=settings");
    const capture = page.getByRole("button", { name: "⌘⇧S", exact: true });
    await capture.click();
    await page.keyboard.press("Alt+Shift+KeyK");
    await expect(page.getByRole("button", { name: "⌥⇧K" })).toBeVisible();

    await page.getByRole("button", { name: "⌥⇧K" }).click();
    await page.keyboard.press("Meta+Shift+KeyN");
    await expect(page.getByText("A shortcut is used for two actions")).toBeVisible();
    await page.getByRole("button", { name: "Restore defaults" }).click();
    await expect(page.getByRole("button", { name: "⌘⇧S", exact: true })).toBeVisible();
  });

  test("Done returns to the chat", async ({ page }) => {
    await open(page, "view=settings");
    await page.getByRole("button", { name: "Done" }).click();
    await expect(page.getByText("What are the ways to define a variable in JavaScript?")).toBeVisible();
  });
});

test.describe("profiles", () => {
  test("create, edit, add a document, and delete a profile", async ({ page }) => {
    await open(page, "view=profiles");
    await page.getByPlaceholder("New profile name").fill("Standups");
    await page.getByRole("button", { name: "Add profile" }).click();
    const instructions = page.getByRole("textbox").nth(2);
    await expect(page.getByRole("button", { name: "Standups" })).toBeVisible();
    await instructions.fill("Bullet points only.");
    await page.getByRole("button", { name: "Save changes" }).click();
    await expect(page.getByRole("button", { name: "Save changes" })).toBeDisabled();

    await mockDb(page, { dialog: ["/Users/me/team.md"] });
    await page.getByRole("button", { name: "Add…" }).click();
    await expect(page.getByText("team.md")).toBeVisible();

    await page.getByRole("button", { name: "Delete…" }).click();
    await page.getByRole("button", { name: "Delete profile and its index" }).click();
    await expect(page.getByRole("button", { name: "Standups" })).toHaveCount(0);
  });
});

test.describe("warnings", () => {
  test("activity in the Codex CLI holds the message until the user chooses", async ({ page }) => {
    await open(page);
    await mockDb(page, { external: { kind: "newTurns", count: 2 } });
    await input(page).fill("Next question");
    await input(page).press("Enter");
    await expect(page.getByText(/2 turn\(s\) were added in Codex CLI/)).toBeVisible();
    await expect(page.getByText("Mock answer to: Next question")).toHaveCount(0);
    await page.getByRole("button", { name: "Send anyway" }).click();
    await expect(page.getByText("Mock answer to: Next question")).toBeVisible();
    await expect(input(page)).toHaveValue("");
  });

  test("errors show in a dismissible banner", async ({ page }) => {
    await open(page, "state=error");
    await expect(page.getByText(/Codex is not signed in/)).toBeVisible();
    await page.getByRole("button", { name: "Dismiss" }).click();
    await expect(page.getByText(/Codex is not signed in/)).toHaveCount(0);
  });
});

test.describe("regressions", () => {
  test("a double Enter sends the message once", async ({ page }) => {
    await open(page, "seed=none");
    await input(page).fill("Only once");
    await input(page).press("Enter");
    await input(page).press("Enter");
    await expect(page.getByText("Mock answer to: Only once")).toBeVisible();
    const counts = await page.evaluate(() => ({
      conversations: window.__mock.db.conversations.length,
      userMessages: window.__mock.db.messages.filter((m) => m.role === "user").length,
    }));
    expect(counts).toEqual({ conversations: 1, userMessages: 1 });
  });

  test("a reply streaming in one conversation does not block another", async ({ page }) => {
    await open(page, "sidebar=1");
    await input(page).fill(`Long ${"question words ".repeat(40)}`);
    await input(page).press("Enter");
    await expect(page.getByRole("button", { name: "Stop the answer (⌘⇧X)" })).toBeVisible();

    await page.getByRole("navigation").getByText("Quicksort complexity").click();
    await expect(page.getByRole("button", { name: "Stop the answer (⌘⇧X)" })).toHaveCount(0);
    await input(page).fill("Meanwhile here");
    await input(page).press("Enter");
    await expect(page.getByText("Mock answer to: Meanwhile here")).toBeVisible();

    await page.getByRole("navigation").getByText("JavaScript variables").click();
    await expect(page.getByText(/Mock answer to: Long question/)).toBeVisible({ timeout: 15_000 });
  });

  test("a transcript that cannot be sent is kept in the input box", async ({ page }) => {
    await open(page, "seed=none");
    await input(page).fill(`Long ${"question words ".repeat(40)}`);
    await input(page).press("Enter");
    await page.getByRole("button", { name: "Record and transcribe (⌘⇧Space)" }).click();
    await page.getByRole("button", { name: "Stop and transcribe (⌘⇧Space)" }).first().click();
    await expect(input(page)).toHaveValue("What is a closure in JavaScript?");
  });

  test("dragging the opacity slider keeps the last value", async ({ page }) => {
    await open(page, "view=settings");
    const slider = page.getByRole("slider", { name: "Background opacity" });
    for (const value of ["70", "60", "50", "40"]) await slider.fill(value);
    await expect(page.getByText("40%")).toBeVisible();
    await expect.poll(() => page.evaluate(() => window.__mock.db.settings.windowOpacity)).toBe(40);
    await page.waitForTimeout(300);
    await expect(page.getByText("40%")).toBeVisible();
  });

  test("changing one setting keeps values stored since the window loaded", async ({ page }) => {
    await open(page, "view=settings");
    await page.evaluate(() => {
      window.__mock.db.settings.speechModel = "largeTurbo";
    });
    await page.getByRole("slider", { name: "Background opacity" }).fill("50");
    await expect.poll(() => page.evaluate(() => window.__mock.db.settings.windowOpacity)).toBe(50);
    expect(await page.evaluate(() => window.__mock.db.settings.speechModel)).toBe("largeTurbo");
  });
});
