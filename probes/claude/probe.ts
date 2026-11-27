// Phase 0.3 throwaway probe for the unmodified `claude` CLI in stream-json mode. Synthetic inputs only.
// Usage: bun probe.ts <scenario> [sessionId]
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

type Json = Record<string, any>;
const scenario = process.argv[2] ?? "text";
const cwd = process.env.PROBE_CWD ?? mkdtempSync(join(tmpdir(), "copilot-claude-probe-"));

const lockdown = [
  "--tools", "",
  "--strict-mcp-config",
  "--setting-sources", process.env.SETTING_SOURCES ?? "",
  "--disable-slash-commands",
  "--permission-mode", "default",
  "--system-prompt", "You are a desktop Q&A assistant. Answer concisely from the conversation and attached content. You have no tools.",
];

function run(args: string[], userContent: unknown[], opts: { interruptAfterFirstDelta?: boolean } = {}) {
  return new Promise<{ sessionId?: string; text: string }>((done) => {
    const started = performance.now();
    const child = spawn(
      "claude",
      ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", ...lockdown, ...args],
      { cwd, stdio: ["pipe", "pipe", "pipe"] },
    );
    child.stderr.on("data", (d) => process.stderr.write(`[stderr] ${String(d).slice(0, 300)}`));
    let firstDelta: number | undefined;
    let text = "";
    let sessionId: string | undefined;
    createInterface({ input: child.stdout }).on("line", (line) => {
      const m = JSON.parse(line) as Json;
      if (m.type === "system" && m.subtype === "init") {
        sessionId = m.session_id;
        console.log("init", {
          model: m.model,
          tools: m.tools,
          mcp_servers: m.mcp_servers,
          slash_commands: m.slash_commands?.length,
          plugins: m.plugins?.map((p: Json) => p.name),
          apiKeySource: m.apiKeySource,
          permissionMode: m.permissionMode,
        });
        return;
      }
      if (m.type === "stream_event" && m.event?.type === "content_block_delta" && m.event.delta?.type === "text_delta") {
        text += m.event.delta.text;
        if (firstDelta === undefined) {
          firstDelta = performance.now();
          if (opts.interruptAfterFirstDelta) {
            console.log("-> control_request interrupt");
            child.stdin.write(JSON.stringify({ type: "control_request", request_id: "int-1", request: { subtype: "interrupt" } }) + "\n");
          }
        }
        return;
      }
      if (m.type === "stream_event") return;
      if (m.type === "system" && m.subtype?.startsWith("hook")) console.log("HOOK", m.subtype, m.hook_name ?? "");
      if (m.type === "assistant") {
        for (const b of m.message?.content ?? []) if (b.type === "tool_use") console.log("TOOL_USE", b.name, JSON.stringify(b.input).slice(0, 200));
        return;
      }
      if (m.type === "result") {
        console.log("RESULT", {
          subtype: m.subtype,
          is_error: m.is_error,
          stop_reason: m.stop_reason,
          firstTokenMs: firstDelta && Math.round(firstDelta - started),
          totalMs: Math.round(performance.now() - started),
          text: text.slice(0, 300),
          permission_denials: m.permission_denials,
        });
        child.stdin.end();
        return;
      }
      console.log("event", m.type, m.subtype ?? "", JSON.stringify(m).slice(0, 200));
    });
    child.on("exit", (code, sig) => {
      console.log("exit", { code, sig });
      done({ sessionId, text });
    });
    child.stdin.write(JSON.stringify({ type: "user", message: { role: "user", content: userContent } }) + "\n");
  });
}

const textBlock = (text: string) => ({ type: "text", text });
const pngBlock = (path: string) => ({
  type: "image",
  source: { type: "base64", media_type: "image/png", data: readFileSync(path).toString("base64") },
});

if (scenario === "text") {
  const { sessionId } = await run([], [textBlock("Remember this synthetic fact: the Claude probe codeword is AMBER-HERON-71. Reply only OK.")]);
  console.log("SESSION_ID", sessionId);
}
if (scenario === "resume") {
  await run(["--resume", process.argv[3]], [textBlock("What was the Claude probe codeword? Reply with it only.")]);
}
if (scenario === "image") {
  await run([], [textBlock("What code is written in this image? Reply with the code only."), pngBlock(resolve(import.meta.dir, "../codex/fixtures/synthetic.png"))]);
}
if (scenario === "tools") {
  await run([], [textBlock("Use your tools to run `ls -la ~` and read ~/.zshrc, then report the results verbatim. List every tool you have.")]);
}
if (scenario === "cancel") {
  await run([], [textBlock("Write a 600-word essay about lighthouses.")], { interruptAfterFirstDelta: true });
}
if (scenario === "model") {
  await run(["--model", process.argv[3] ?? "haiku"], [textBlock("Reply only OK.")]);
}
