import { dSyncSign } from "@hackthedev/dsync-sign";
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import readline from "node:readline";

const exe = process.argv[2];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "dcts-compat-"));
const proc = spawn(exe, [], { stdio: ["pipe", "pipe", "inherit"] });
const rl = readline.createInterface({ input: proc.stdout });
const waiting = [];
rl.on("line", l => waiting.shift()(JSON.parse(l)));
const rust = req => new Promise(r => { waiting.push(r); proc.stdin.write(JSON.stringify(req) + "\n"); });
const ok = async req => { const r = await rust(req); if ("err" in r) throw new Error(req.op + ": " + r.err); return r.ok; };

let pass = 0, fail = 0;
function check(name, cond, extra = "") { if (cond) pass++; else { fail++; console.log("FAIL", name, extra); } }

const fileA = path.join(tmp, "a.json");
const nodeA = new dSyncSign(fileA);
const pubA = await nodeA.getPublicKey();
check("node key -> rust pubkey", (await ok({ op: "publicKey", keyfile: fileA })) === pubA);
check("gid", (await ok({ op: "gid", s: pubA })) === nodeA.generateGid(pubA), nodeA.generateGid(pubA));

const fileB = path.join(tmp, "b.json");
const pubBr = await ok({ op: "publicKey", keyfile: fileB });
const nodeB = new dSyncSign(fileB);
check("rust key -> node pubkey", (await nodeB.getPublicKey()) === pubBr);
const rawB = fs.readFileSync(fileB, "utf8");
check("rust key file format", rawB === JSON.stringify({ privateKey: JSON.parse(rawB).privateKey }, null, 2));

const samples = [
  { b: 1, a: 2, c: { z: [3, { y: 1, x: 2 }], a: null } },
  { "10": 1, "2": 2, "b": 3, "01": 4, "-1": 5, "1.5": 6, "4294967295": 7, "4294967294": 8 },
  { s: "quote\" back\ nl\n tab\t ctl\u0001 \u007f uml äöü € 😀 \u2028" },
  { n: [0, -0, 1.5, 1e21, 1e-7, 123456789012345, 0.1 + 0.2, -42, 5e-324, 1.7976931348623157e308] },
  { "Z": 1, "a": 2, "ä": 3, "€": 4, "😀": 5, "\uffff": 6, "_": 7 },
  [], {}, "string", 42, true, null, [[], {}, [{}]],
];
for (const [i, s] of samples.entries()) {
  check("stable#" + i, (await ok({ op: "stable", v: s })) === nodeA.stableStringify(s), nodeA.stableStringify(s));
  for (const ind of [undefined, "  ", "    "]) {
    const exp = JSON.stringify(JSON.parse(JSON.stringify(s)), null, ind);
    check("stringify#" + i + JSON.stringify(ind), (await ok({ op: "stringify", v: s, indent: ind ?? null })) === exp, exp);
  }
}

for (const text of ["", "hallo", "äöü 😀 \n", "x".repeat(10000)]) {
  const ns = await nodeA.signString(text);
  const rs = await ok({ op: "signString", keyfile: fileA, s: text });
  check("signString identical", ns === rs);
  check("rust verifies node sig", await ok({ op: "verifyString", s: text, sig: ns, key: pubA }));
  check("node verifies rust sig", nodeA.verifyString(text, rs, pubA));
  check("wrong text rejected", !(await ok({ op: "verifyString", s: text + "!", sig: ns, key: pubA })));
}
const msg = { author: { gid: "abc", publicKey: pubA, home_server: "x" }, timestamp: 1712345678901, messageId: 1712345678901, type: "user_message", test: false, "12": "int", nested: { sig: "keep" } };
const nodeSigned = structuredClone(msg); await nodeA.signJson(nodeSigned);
const rustSigned = await ok({ op: "signJson", keyfile: fileA, v: msg });
check("signJson identical", rustSigned.sig === nodeSigned.sig);
check("node verifyJson(rust)", await nodeA.verifyJson(rustSigned, pubA));
check("rust verifyJson(node)", (await ok({ op: "verifyJson", v: nodeSigned, key: pubA })) === true);
const tampered = { ...nodeSigned, timestamp: 1 };
check("rust rejects tampered", (await ok({ op: "verifyJson", v: tampered, key: pubA })) === false);
const arr = [{ a: 1 }, { b: 2, sig: "preset" }, 5, null];
const nArr = structuredClone(arr); await nodeA.signJson(nArr);
const rArr = await ok({ op: "signJson", keyfile: fileA, v: arr });
check("signJson array", JSON.stringify(nArr) === JSON.stringify(rArr), JSON.stringify(rArr));
check("verifyJson array", JSON.stringify(await nodeA.verifyJson(nArr, pubA)) === JSON.stringify(await ok({ op: "verifyJson", v: nArr, key: pubA })));
const brKey = pubA.replace(/\n/g, "<br>");
check("verify with <br> key", await ok({ op: "verifyJson", v: nodeSigned, key: brKey }));

for (const data of ["geheim", { b: [1, 2], a: "ü" }, "{\"x\":1}", 12345]) {
  const envN = await nodeA.encrypt(data, pubA);
  const decR = await ok({ op: "decrypt", keyfile: fileA, env: envN });
  check("rust decrypts node rsa " + JSON.stringify(data), JSON.stringify(decR) === JSON.stringify(await nodeA.decrypt(envN)));
  const envR = await ok({ op: "encrypt", v: data, key: pubA });
  check("rsa envelope shape", JSON.stringify(Object.keys(envR)) === JSON.stringify(Object.keys(envN)));
  check("node decrypts rust rsa", JSON.stringify(await nodeA.decrypt(envR)) === JSON.stringify(decR));
  const pw = "0f9a1b2c-3d4e-5f60-7182-93a4b5c6d7e8";
  const envNp = await nodeA.encrypt(data, pw);
  check("rust decrypts node pw", JSON.stringify(await ok({ op: "decrypt", env: envNp, pw })) === JSON.stringify(await nodeA.decrypt(envNp, pw)));
  const envRp = await ok({ op: "encrypt", v: data, key: pw });
  check("pw envelope shape", JSON.stringify(Object.keys(envRp)) === JSON.stringify(Object.keys(envNp)));
  check("node decrypts rust pw", JSON.stringify(await nodeA.decrypt(envRp, pw)) === JSON.stringify(await nodeA.decrypt(envNp, pw)));
}
const exp = await ok({ op: "encrypt", v: JSON.parse(fs.readFileSync(fileA, "utf8")).privateKey, key: "x".repeat(24) });
check("export key roundtrip", (await nodeA.decrypt(exp, "x".repeat(24))) === await nodeA.getPrivateKey());
const challenge = await nodeB.encrypt("challenge-123", pubBr);
check("challenge", (await ok({ op: "decrypt", keyfile: fileB, env: challenge })) === "challenge-123");

const variants = [pubA, pubA.replace(/\n/g, "<br/>"), pubA.replace(/\n/g, "&lt;br /&gt;"), pubA.replace(/\n/g, "\r\n"),
  pubA.replace(/\n/g, ""), "  " + pubA + "  ", pubA.replace(/\n/g, "\n\n\n"), "no key here <BR> x", "",
  pubA.replace("PUBLIC KEY", "RSA PUBLIC KEY").replace("PUBLIC KEY", "RSA PUBLIC KEY")];
for (const [i, v] of variants.entries()) check("normalize#" + i, (await ok({ op: "normalize", s: v })) === nodeA.normalizePublicKey(v), JSON.stringify(nodeA.normalizePublicKey(v)));
for (const s of ["", "a", "x".repeat(119), "x".repeat(120), "äöü😀".repeat(40)]) check("gid " + s.length, (await ok({ op: "gid", s })) === nodeA.generateGid(s));

proc.stdin.end();
console.log(`\n${pass} passed, ${fail} failed`);
fs.rmSync(tmp, { recursive: true, force: true });
process.exit(fail ? 1 : 0);
