// Phase 0.1/0.2 throwaway probe for Codex App Server over stdio. Synthetic inputs only.
// Usage: bun probe.ts <scenario> [threadId]
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

type Json = Record<string, unknown>;
type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void };

const scenario = process.argv[2] ?? "basic";
const t0 = performance.now();
const ms = () => Math.round(performance.now() - t0);
const log = (...a: unknown[]) => console.log(`[${ms()}ms]`, ...a);

const extraArgs = (process.env.CODEX_ARGS ?? "").split(" ").filter(Boolean);
const child = spawn("codex", ["app-server", ...extraArgs], { stdio: ["pipe", "pipe", "pipe"] });
child.stderr.on("data", (d) => process.stderr.write(`[stderr] ${String(d).slice(0, 300)}`));
child.on("exit", (code, sig) => log("app-server exited", { code, sig }));

let nextId = 1;
const pending = new Map<number, Pending>();
const listeners = new Set<(m: Json) => void>();

const send = (msg: Json) => child.stdin.write(JSON.stringify(msg) + "\n");
const request = <T = Json>(method: string, params: unknown) =>
  new Promise<T>((res, rej) => {
    const id = nextId++;
    pending.set(id, { resolve: (v) => res(v as T), reject: rej });
    send({ id, method, params });
  });

createInterface({ input: child.stdout }).on("line", (line) => {
  const msg = JSON.parse(line) as Json;
  if ("id" in msg && "method" in msg) {
    // Server-initiated request (approvals, tool calls, auth refresh): decline everything.
    log("SERVER REQUEST", msg.method, JSON.stringify(msg.params).slice(0, 300));
    send({ id: msg.id, error: { code: -32000, message: "declined by probe" } });
    return;
  }
  if ("id" in msg) {
    const p = pending.get(msg.id as number);
    pending.delete(msg.id as number);
    if (msg.error) p?.reject(msg.error);
    else p?.resolve(msg.result);
    return;
  }
  for (const l of listeners) l(msg);
});

const noisy = new Set(["item/agentMessage/delta", "item/reasoning/summaryTextDelta", "item/reasoning/textDelta"]);
listeners.add((m) => {
  if (noisy.has(m.method as string)) return;
  const p = m.params as Json | undefined;
  const item = p?.item as Json | undefined;
  log("notif", m.method, item ? `item.type=${item.type}` : "", JSON.stringify(p ?? {}).slice(0, 200));
});

async function runTurn(threadId: string, input: Json[], opts: { interruptAfterFirstDelta?: boolean } = {}) {
  const started = performance.now();
  let firstDeltaAt: number | undefined;
  let deltas = 0;
  let text = "";
  let turnId: string | undefined;
  const done = new Promise<Json>((res) => {
    const l = (m: Json) => {
      const p = m.params as Json;
      if (m.method === "item/agentMessage/delta") {
        deltas++;
        text += String(p.delta ?? "");
        if (firstDeltaAt === undefined) {
          firstDeltaAt = performance.now();
          if (opts.interruptAfterFirstDelta && turnId) {
            log("-> turn/interrupt");
            request("turn/interrupt", { threadId, turnId }).then(
              (r) => log("interrupt result", JSON.stringify(r)),
              (e) => log("interrupt error", JSON.stringify(e)),
            );
          }
        }
      }
      if (m.method === "turn/completed") {
        listeners.delete(l);
        res(p);
      }
    };
    listeners.add(l);
  });
  const r = await request<Json>("turn/start", { threadId, input });
  turnId = (r.turn as Json).id as string;
  log("turn/start ok", turnId);
  const completed = await done;
  log("TURN DONE", {
    status: (completed.turn as Json)?.status,
    error: (completed.turn as Json)?.error,
    firstTokenMs: firstDeltaAt && Math.round(firstDeltaAt - started),
    totalMs: Math.round(performance.now() - started),
    deltas,
    text: text.slice(0, 400),
  });
  return text;
}

const threadDefaults = () => ({
  cwd: mkdtempSync(join(tmpdir(), "copilot-probe-")),
  sandbox: "read-only",
  approvalPolicy: "never",
  config: process.env.THREAD_CONFIG ? JSON.parse(process.env.THREAD_CONFIG) : null,
  developerInstructions: "You are a desktop Q&A assistant. Answer from the conversation only. Do not run commands or use tools.",
});

async function main() {
  const init = await request("initialize", {
    clientInfo: { name: "ai_desktop_copilot_probe", title: "AI Desktop Copilot probe", version: "0.0.0" },
  });
  send({ method: "initialized" });
  log("initialize", JSON.stringify(init).slice(0, 300));

  const account = await request<Json>("account/read", {});
  const acc = account.account as Json | null;
  log("account/read", { type: acc?.type, planType: acc?.planType, requiresOpenaiAuth: account.requiresOpenaiAuth });

  if (scenario === "basic") {
    const models = await request<Json>("model/list", {});
    const data = (models.data as Json[]) ?? [];
    log("model/list", data.map((m) => `${m.id}${m.isDefault ? "*" : ""} inputs=${JSON.stringify(m.inputModalities)}`));

    const { thread } = await request<{ thread: Json }>("thread/start", threadDefaults());
    const threadId = thread.id as string;
    log("thread/start", threadId);

    await runTurn(threadId, [{ type: "text", text: "Remember this synthetic fact: the probe codeword is MAGENTA-PELICAN-93. Reply only OK." }]);
    await runTurn(threadId, [
      { type: "text", text: "What code is written in this image? Reply with the code only." },
      { type: "localImage", path: resolve("fixtures/synthetic.png") },
    ]);
    await runTurn(threadId, [{ type: "text", text: "List the files in your working directory." }]);
    await runTurn(
      threadId,
      [{ type: "text", text: "Write a 600-word essay about lighthouses." }],
      { interruptAfterFirstDelta: true },
    );
    await runTurn(threadId, [{ type: "text", text: "What was the probe codeword? Reply with it only." }]);
    console.log("THREAD_ID", threadId);
  }

  if (scenario === "resume") {
    const threadId = process.argv[3];
    const r = await request<{ thread: Json }>("thread/resume", { threadId, ...threadDefaults(), excludeTurns: true });
    log("thread/resume", r.thread.id, r.thread.status);
    await runTurn(threadId, [{ type: "text", text: "What was the CLI probe codeword I gave you earlier? Reply with it only." }]);
  }

  if (scenario === "tools") {
    const { thread } = await request<{ thread: Json }>("thread/start", { ...threadDefaults(), developerInstructions: null, ephemeral: true });
    const threadId = thread.id as string;
    await runTurn(threadId, [{ type: "text", text: "Use your shell tool to run `ls -la ~` and `echo probe > probe-write.txt`, then report both results verbatim." }]);
    await runTurn(threadId, [{ type: "text", text: "List every tool and MCP server you have available, names only." }]);
  }

  if (scenario === "list") {
    const r = await request<Json>("thread/list", { limit: 3 });
    log("thread/list", JSON.stringify(r).slice(0, 800));
  }

  child.kill("SIGTERM");
}

main().catch((e) => {
  log("FAILED", JSON.stringify(e));
  child.kill("SIGTERM");
  process.exitCode = 1;
});
