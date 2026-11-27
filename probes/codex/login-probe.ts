import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
const child = spawn("codex", ["app-server"], { stdio: ["pipe", "pipe", "inherit"], env: { ...process.env, CODEX_HOME: process.argv[2] } });
const send = (m: object) => child.stdin.write(JSON.stringify(m) + "\n");
createInterface({ input: child.stdout }).on("line", (l) => {
  const m = JSON.parse(l);
  const s = JSON.stringify(m).replace(/https?:\/\/\S+?(?=["\\])/g, "<url>").slice(0, 300);
  console.log(s);
  if (m.id === 1) { send({ method: "initialized" }); send({ id: 2, method: "account/read", params: {} }); }
  if (m.id === 2) send({ id: 3, method: "account/login/start", params: { type: "chatgptDeviceCode" } });
  if (m.id === 3) send({ id: 4, method: "account/login/cancel", params: { loginId: m.result?.loginId } });
  if (m.id === 4) child.kill();
});
send({ id: 1, method: "initialize", params: { clientInfo: { name: "ai_desktop_copilot_probe", version: "0.0.0" } } });
