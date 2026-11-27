// Checks whether clientUserMessageId survives into persisted thread history (basis for no-replay reconciliation).
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
const threadId = process.argv[2];
const clientId = `probe-${Date.now()}`;
const child = spawn("codex", ["app-server"], { stdio: ["pipe", "pipe", "ignore"] });
const send = (m: object) => child.stdin.write(JSON.stringify(m) + "\n");
createInterface({ input: child.stdout }).on("line", (l) => {
  const m = JSON.parse(l);
  if (m.id === 1) { send({ method: "initialized" }); send({ id: 2, method: "thread/resume", params: { threadId, excludeTurns: true, sandbox: "read-only", approvalPolicy: "never" } }); }
  if (m.id === 2) send({ id: 3, method: "turn/start", params: { threadId, clientUserMessageId: clientId, input: [{ type: "text", text: "Reply only OK." }] } });
  if (m.method === "turn/completed") { child.kill(); reread(); }
});
send({ id: 1, method: "initialize", params: { clientInfo: { name: "ai_desktop_copilot_probe", version: "0.0.0" } } });

function reread() {
  const c = spawn("codex", ["app-server"], { stdio: ["pipe", "pipe", "ignore"] });
  const s = (m: object) => c.stdin.write(JSON.stringify(m) + "\n");
  createInterface({ input: c.stdout }).on("line", (l) => {
    const m = JSON.parse(l);
    if (m.id === 1) { s({ method: "initialized" }); s({ id: 2, method: "thread/read", params: { threadId, includeTurns: true } }); }
    if (m.id === 2) {
      const raw = JSON.stringify(m);
      console.log("fresh process sees clientId:", raw.includes(clientId), m.error ? JSON.stringify(m.error) : "");
      c.kill();
    }
  });
  s({ id: 1, method: "initialize", params: { clientInfo: { name: "ai_desktop_copilot_probe", version: "0.0.0" } } });
}
