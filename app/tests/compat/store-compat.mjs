import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import fs from "node:fs"; import path from "node:path"; import os from "node:os"; import readline from "node:readline";
const require = createRequire(import.meta.url);
const Settings = require("./legacy-settings.cjs");

const exe = process.argv[2];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "dcts-store-"));
const dirN = path.join(tmp, "node"), dirR = path.join(tmp, "rust");
fs.mkdirSync(dirN); fs.mkdirSync(dirR);
const legacy = JSON.stringify({ servers: { "legacy.example": { name: "Legacy" } }, user: { alias: "old" }, "window.bounds": { x: 1, y: 2, width: 3, height: 4 } }, null, 2);
fs.writeFileSync(path.join(dirN, "settings.json"), legacy); fs.writeFileSync(path.join(dirR, "settings.json"), legacy);
await Settings.initSettings(dirN);

const proc = spawn(exe, [], { stdio: ["pipe", "pipe", "inherit"] });
const rl = readline.createInterface({ input: proc.stdout }); const waiting = [];
rl.on("line", l => waiting.shift()(JSON.parse(l)));
const rust = (method, args) => new Promise(r => { waiting.push(r); proc.stdin.write(JSON.stringify({ op: "store", dir: dirR, method, args }) + "\n"); });

const M = Settings.Message, S = Settings.Server, Se = Settings.Session;
const node = {
  saveChat: (a) => M.saveChat(...a), saveMessage: (a) => M.saveMessage(...a), getChat: (a) => M.getChat(...a),
  getChats: () => M.getChats(), getMessages: (a) => M.getMessages(...a), getChatLastMessage: (a) => M.getChatLastMessage(...a),
  getChatsUnread: () => M.getChatsUnread(), deleteChat: (a) => M.deleteChat(...a),
  serverSave: (a) => S.save(...a), getServer: (a) => S.getServer(...a), getServers: () => S.getServers(), deleteServer: (a) => S.deleteServer(...a),
  setHomeServer: (a) => S.setHomeServer(...a), getHomeServer: () => S.getHomeServer(),
  saveSession: (a) => Se.saveSession(...a), getSession: (a) => Se.getSession(...a), deleteSession: (a) => Se.deleteSession(...a),
  userSet: async ([k, v]) => { Settings.settings.user[k] = v; await Settings.saveSettings(); },
  saveSetting: ([k, v]) => Settings.saveSetting(k, v),
};
let pass = 0, fail = 0;
const origLog = console.log; console.log = () => {};
async function op(method, ...args) {
  let n; try { n = { ok: (await node[method](args)) ?? null }; } catch (e) { n = { err: String(e.message) }; }
  const r = await rust(method, args);
  const nj = JSON.stringify(n.ok !== undefined ? n.ok : "ERR"), rj = JSON.stringify(r.ok !== undefined ? r.ok : "ERR");
  if (nj === rj) pass++; else { fail++; origLog("FAIL", method, JSON.stringify(args).slice(0, 80), "\n node:", nj.slice(0, 300), "\n rust:", rj.slice(0, 300)); }
}

const gid = "TUlJQklqQU5CZ2txaGtpRzl3MEJBUUVGQUFPQ0FROEFNSUlC";
await op("getServers");
await op("getServer", "legacy.example");
await op("saveChat", gid, { publicKey: "pk", gid, title: "@" + gid, host: "chat.dcts.community", home_server: "chat.dcts.community", lastMessage: null, icon: null });
for (let i = 0; i < 55; i++) await op("saveMessage", gid, 1700000000000 + i * 1000, { messageId: 1700000000000 + i * 1000, timestamp: 1700000000000 + i * 1000, type: "user_message", text: "m" + i, "ü": [1.5, null, true] });
await op("saveMessage", "chat.dcts.community", "5", { messageId: "5", timestamp: 1600000000000, isServer: true, message: "srv" });
await op("getChat", gid);
await op("getChat", "missing");
await op("getMessages", gid);
await op("getMessages", gid, 1700000030000, true);
await op("getMessages", gid, 1700000030000, false);
await op("getMessages", gid, 1700000030000, null);
await op("getMessages", gid, "1700000030000");
await op("getChatLastMessage", gid);
await op("getChats");
await op("getChatsUnread");
await op("saveChat", gid, { publicKey: "pk", gid, lastRead: 1800000000000 });
await op("getChatsUnread");
await op("serverSave", "localhost:2052", { name: "Local", slots: { online: 1 } });
await op("serverSave", "localhost:2052", false);
await op("serverSave", "localhost:2052", { voip: true }, true);
await op("serverSave", "ä/ü weird", { name: "x" });
await op("getServer", "localhost:2052");
await op("getServers");
await op("setHomeServer", "localhost:2052");
await op("getHomeServer");
await op("saveSession", "localhost:2052", "sess-1");
await op("saveSession", "chat.dcts.community", "sess-2");
await op("getSession", "localhost:2052");
await op("deleteSession", "localhost:2052");
await op("getSession", "localhost:2052");
await op("userSet", "nickname", "Nick");
await op("userSet", "consistent", false);
await op("saveSetting", "window.bounds", { x: 10, y: 20, width: 1080, height: 720 });
await op("deleteServer", "localhost:2052");
await op("getHomeServer");
await op("getServers");
await op("deleteChat", "chat.dcts.community");
await op("getChats");
proc.stdin.end();
console.log = origLog;

function tree(dir, base = dir, out = {}) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) { out[path.relative(base, p) + "/"] = ""; tree(p, base, out); }
    else out[path.relative(base, p)] = fs.readFileSync(p, "utf8").replace(/"lastOnline": \d+/g, '"lastOnline": X');
  }
  return out;
}
const tn = tree(dirN), tr = tree(dirR);
for (const k of new Set([...Object.keys(tn), ...Object.keys(tr)])) {
  if (tn[k] === tr[k]) pass++; else { fail++; console.log("FILE DIFF", k, "\n node:", JSON.stringify(tn[k]).slice(0, 400), "\n rust:", JSON.stringify(tr[k]).slice(0, 400)); }
}
console.log(`\n${pass} passed, ${fail} failed (${Object.keys(tn).length} files/dirs compared)`);
fs.rmSync(tmp, { recursive: true, force: true });
process.exit(fail ? 1 : 0);
