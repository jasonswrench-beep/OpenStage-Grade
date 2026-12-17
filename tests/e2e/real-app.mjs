// SPDX-License-Identifier: Apache-2.0
// Runs the real desktop app (the debug build) through a grading session with synthetic students and checks what an instructor
// would see. Windows only, because it drives the app's WebView2 window through its debugging port.
//
//   cd src-tauri && cargo build        (once, and after Rust changes; run it from PowerShell, not Git Bash)
//   node tests/e2e/real-app.mjs
//
// It starts the page server if it is not running, opens the app on a second screen when there is one, makes a throwaway course in
// the temp folder, and deletes it afterwards. Native file pickers cannot be scripted, so the steps behind them (creating the course,
// importing the roster, adding files, choosing export folders) call the same backend commands the pickers lead to.
// Everything else goes through the interface: keys, clicks, typing. Exits 1 if any check fails.

import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const exe = path.join(repo, "src-tauri", "target", "debug", "openstage-grade.exe");
const port = 9333 + Math.floor(Math.random() * 500);
const work = fs.mkdtempSync(path.join(os.tmpdir(), "osg-e2e-"));
const fwd = (p) => p.replaceAll("\\", "/");
const inbox = path.join(work, "inbox");
const course = path.join(work, "course");
const exports = path.join(work, "exports");
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// ------------------------------------------------------------------------------------------------------------------- results
const results = [];
function check(name, ok, detail = "") {
  results.push({ name, ok: !!ok });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${ok || !detail ? "" : `\n      ${String(detail).slice(0, 400)}`}`);
}

// ------------------------------------------------------------------------------------------------------------- synthetic data
const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
/** A zip with stored (uncompressed) entries: enough for a .docx. */
function zip(entries) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const [name, text] of entries) {
    const data = Buffer.from(text, "utf8");
    const n = Buffer.from(name, "utf8");
    const crc = crc32(data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0); local.writeUInt16LE(20, 4); local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(data.length, 18); local.writeUInt32LE(data.length, 22); local.writeUInt16LE(n.length, 26);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0); central.writeUInt16LE(20, 4); central.writeUInt16LE(20, 6); central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(data.length, 20); central.writeUInt32LE(data.length, 24); central.writeUInt16LE(n.length, 28);
    central.writeUInt32LE(offset, 42);
    locals.push(local, n, data);
    centrals.push(central, n);
    offset += 30 + n.length + data.length;
  }
  const cd = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(cd.length, 12); end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, cd, end]);
}
function makeInbox() {
  fs.mkdirSync(inbox, { recursive: true });
  fs.writeFileSync(path.join(inbox, "roster.csv"), "Name,Student ID,Email\nAda Lovelace,1001,alovelace@example.edu\nBo Chen,1002,bchen@example.edu\nCy Diaz,1003,cdiaz@example.edu\nDee Evans,1004,devans@example.edu\n");
  const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"';
  const lines = fs.readFileSync(path.join(repo, "crates/apa7/tests/fixtures/planted_errors.md"), "utf8").split(/\r?\n/).filter((l) => l.trim());
  const bodyOf = (ls) => ls.map((l) => l.startsWith("# ")
    ? `<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t xml:space="preserve">${esc(l.slice(2))}</w:t></w:r></w:p>`
    : `<w:p><w:r><w:t xml:space="preserve">${esc(l)}</w:t></w:r></w:p>`).join("");
  const x = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
  const docx = (name, body) => fs.writeFileSync(path.join(inbox, name), zip([
    ["[Content_Types].xml", `${x}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>`],
    ["_rels/.rels", `${x}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>`],
    ["word/document.xml", `${x}<w:document ${W}><w:body>${body}<w:sectPr/></w:body></w:document>`],
    ["word/_rels/document.xml.rels", `${x}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>`],
    ["word/styles.xml", `${x}<w:styles ${W}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:rPr><w:b/></w:rPr></w:style></w:styles>`],
  ]));
  docx("Lovelace_Ada_paper.docx", bodyOf(lines));
  docx("Lovelace_Ada_grammar.docx", bodyOf(["She could of finished early.", "Most students sleep less then they need.", "The data came from an university in Ohio.", "The teacher recieved an award.", "This shows a clear trend.", "They changed it.", "Studies show that sleep helps memory."]));
  // 20 seconds of a 440 Hz tone.
  const rate = 16000, n = rate * 20, wav = Buffer.alloc(44 + n * 2);
  wav.write("RIFF", 0); wav.writeUInt32LE(36 + n * 2, 4); wav.write("WAVEfmt ", 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(1, 22); wav.writeUInt32LE(rate, 24); wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34);
  wav.write("data", 36); wav.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) wav.writeInt16LE(Math.round(3000 * Math.sin((2 * Math.PI * 440 * i) / rate)), 44 + i * 2);
  fs.writeFileSync(path.join(inbox, "Chen_Bo_speech.wav"), wav);
  fs.copyFileSync(path.join(repo, "crates/apa7/tests/fixtures/clean_paper.md"), path.join(inbox, "Evans_Dee_outline.md"));
}

// ------------------------------------------------------------------------------------------------------------- processes
let vite = null;
let app = null;
async function up(url) {
  try { return (await fetch(url)).ok; } catch { return false; }
}
async function startVite() {
  if (await up("http://localhost:1440/")) return;
  vite = spawn(process.execPath, [path.join(repo, "node_modules/vite/bin/vite.js")], { cwd: repo, stdio: "ignore" });
  for (let i = 0; i < 60 && !(await up("http://localhost:1440/")); i++) await wait(500);
}
async function startApp() {
  app = spawn(exe, [], { cwd: path.dirname(exe), stdio: "ignore", env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` } });
  for (let i = 0; i < 60; i++) {
    await wait(500);
    try {
      const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page");
      if (page) { await connect(page.webSocketDebuggerUrl); break; }
    } catch { /* not up yet */ }
  }
  for (let i = 0; i < 40 && !(await js("document.querySelector('.status-bar') !== null").catch(() => false)); i++) await wait(250);
  placeWindow();
}
/** Puts the app window on a screen other than the main one, when there is one, so testing leaves the main screen free. */
function placeWindow() {
  const ps = `
Add-Type -AssemblyName System.Windows.Forms
Add-Type 'using System; using System.Runtime.InteropServices; public class OsgW { [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int ht,bool r); }'
$s = [System.Windows.Forms.Screen]::AllScreens | Where-Object { -not $_.Primary } | Select-Object -First 1
if ($s) { $a = $s.WorkingArea; [OsgW]::MoveWindow([IntPtr][long]${"$"}env:OSG_HWND, $a.X + 40, $a.Y + 40, [Math]::Min(1400, $a.Width - 80), [Math]::Min(900, $a.Height - 80), $true) | Out-Null }`;
  try {
    const hwnd = execFileSync("powershell.exe", ["-NoProfile", "-Command", `(Get-Process -Id ${app.pid}).MainWindowHandle`]).toString().trim();
    if (hwnd && hwnd !== "0") execFileSync("powershell.exe", ["-NoProfile", "-Command", ps], { env: { ...process.env, OSG_HWND: hwnd } });
  } catch { /* stays where it opened */ }
}
async function killApp() {
  if (!app) return;
  const done = new Promise((r) => app.once("exit", r));
  app.kill(); // TerminateProcess: a force-quit
  await done;
  app = null;
  ws?.close();
}

// ------------------------------------------------------------------------------------------------------------- page control
let ws = null, seq = 0;
const pending = new Map();
function connect(url) {
  return new Promise((resolve, reject) => {
    ws = new WebSocket(url);
    ws.onmessage = (m) => { const d = JSON.parse(m.data); pending.get(d.id)?.(d); pending.delete(d.id); };
    ws.onopen = resolve;
    ws.onerror = reject;
  });
}
const send = (method, params = {}) => new Promise((r) => { const id = ++seq; pending.set(id, r); ws.send(JSON.stringify({ id, method, params })); });
/** Runs `body` (an async function body) in the page and returns its value. */
async function js(body) {
  const expression = `(async () => { ${body.includes("return") ? body : `return (${body})`} })()`;
  const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description ?? "page error");
  return r.result?.result?.value;
}
const invoke = (cmd, args = {}) => js(`return await window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
async function key(k, ...mods) {
  const m = (mods.includes("alt") ? 1 : 0) | (mods.includes("ctrl") ? 2 : 0) | (mods.includes("shift") ? 8 : 0);
  const named = { Escape: 27, Enter: 13, Tab: 9, Backspace: 8, Delete: 46, ArrowUp: 38, ArrowDown: 40, ArrowLeft: 37, ArrowRight: 39, " ": 32 };
  const vk = named[k] ?? k.toUpperCase().charCodeAt(0);
  const code = k === " " ? "Space" : named[k] ? k : /^\d$/.test(k) ? `Digit${k}` : `Key${k.toUpperCase()}`;
  for (const type of ["rawKeyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: k, code, modifiers: m, windowsVirtualKeyCode: vk });
  await wait(120);
}
async function type(text) {
  for (const ch of text) await send("Input.insertText", { text: ch });
}
const click = (selector, text) => js(`const b=[...document.querySelectorAll(${JSON.stringify(selector)})].find(e=>e.textContent.includes(${JSON.stringify(text)})); if(!b) return false; b.click(); return true`);
const statusText = () => js("document.querySelector('[role=status]').innerText");
const heading = () => js("[...document.querySelectorAll('h1')].map(h=>h.textContent)");
/** Elements marked hidden that a style still shows. Should always be none. */
const shownHidden = () => js("[...document.querySelectorAll('[hidden]')].filter(e=>getComputedStyle(e).display!=='none').map(e=>e.tagName+'.'+e.className+': '+e.textContent.slice(0,40))");
async function settle(test, ms = 6000) {
  for (let t = 0; t < ms; t += 150) { if (await js(test).catch(() => false)) return true; await wait(150); }
  return false;
}
async function openGrading(student = "Ada Lovelace") {
  await click("header button", "Assignments");
  await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.startsWith('Paper 1'))");
  await click("main button", "Paper 1");
  await settle("document.querySelector('main table') !== null");
  await js(`const row=[...document.querySelectorAll('main tr')].find(r=>r.textContent.includes(${JSON.stringify(student)})); [...row.querySelectorAll('button')].find(b=>b.textContent.trim()==='Grade').click(); return 1`);
  await settle(`document.querySelector('h1')?.textContent === 'Grading: ${student}'`);
}
const railOpen = async (name) => { await click(".evaluation-rail button", name); await wait(400); };

/** A one-page synthetic PDF in 12-point Courier: lines as [x, words], double spaced, or [x, words, height on the page]. */
function courierPdf(lines) {
  const body = lines.map(([x, t, y], i) => `BT /F1 12 Tf ${x} ${y ?? 700 - i * 28} Td (${t.replace(/[()\\]/g, "\\$&")}) Tj ET`).join("\n");
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R /Resources << /Font << /F1 4 0 R >> >> >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>",
    `<< /Length ${body.length} >>\nstream\n${body}\nendstream`,
  ];
  let out = "%PDF-1.4\n";
  const at = objects.map((o, i) => { const pos = out.length; out += `${i + 1} 0 obj\n${o}\nendobj\n`; return pos; });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${at.map((p) => `${String(p).padStart(10, "0")} 00000 n \n`).join("")}`;
  return out + `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
}

// ------------------------------------------------------------------------------------------------------------- the run
async function run() {
  makeInbox();
  await startVite();
  await startApp();
  check("The app starts and shows the Local only badge", await js("document.querySelector('.badge-local')?.textContent.includes('Local only')"));

  // Course setup, through the backend commands the file pickers lead to.
  await invoke("course_create", { dir: fwd(course), name: "E2E Course" });
  const builtIn = await invoke("comment_list");
  const apa104 = builtIn.find((c) => c.catalogId === "APA-104");
  check("A new course holds the 710 built-in comments, unused, and nothing else", builtIn.length === 710 && builtIn.every((c) => c.catalogId && c.uses === 0), String(builtIn.length));
  check("APA-104 is reachable with its shortcut, subject and section", apa104?.code === "apa-104" && apa104.subject === "APA Style" && apa104.section === "Quotations and paraphrases" && apa104.text.endsWith("See APA Style Manual, sections 8.25–8.26 (7th ed.)."), JSON.stringify(apa104));
  await invoke("sample_file", { kind: "rubric", path: fwd(path.join(inbox, "sample rubric.docx")) });
  const tables = await invoke("rubric_file_tables", { path: fwd(path.join(inbox, "sample rubric.docx")) });
  const reading = await invoke("rubric_file_read", { path: fwd(path.join(inbox, "sample rubric.docx")), index: 0, transpose: false, name: "Sample" });
  check("A rubric grid in a Word file is read with its criteria, levels and points", tables.length === 1 && reading.layout === "grid" && reading.rubric.criteria.length === 3 && reading.rubric.criteria[0].levels[0].score === 4000, JSON.stringify(reading).slice(0, 300));
  const pv = await invoke("roster_preview", { path: fwd(path.join(inbox, "roster.csv")) });
  await invoke("roster_import", { path: fwd(path.join(inbox, "roster.csv")), mapping: pv.mapping });
  const lv = (m) => [["Exemplary", m], ["Proficient", m * 0.8], ["Developing", m * 0.6], ["Beginning", m * 0.3]].map(([label, s]) => ({ id: null, label, score: Math.round(s), description: `${label} work.` }));
  const rubric = await invoke("rubric_save", { rubric: { id: null, name: "Persuasive paper", weighted: false, criteria: [
    { id: null, title: "Thesis", description: "Clear arguable claim", max: 5000, weight: null, levels: lv(5000), subrows: [] },
    { id: null, title: "Evidence", description: "Sources support claims", max: 10000, weight: null, levels: [], subrows: [
      { id: null, letter: "A", title: "Quality of sources", max: 5000, levels: lv(5000) },
      { id: null, letter: "B", title: "Integration", max: 5000, levels: lv(5000) }] },
    { id: null, title: "APA style", description: "Citations and references", max: 5000, weight: null, levels: lv(5000), subrows: [] }] } });
  const a = await invoke("assignment_create", { name: "Paper 1", rubricId: rubric.id });
  const m = await invoke("work_match", { assignmentId: a.id, paths: ["Lovelace_Ada_paper.docx", "Chen_Bo_speech.wav", "Evans_Dee_outline.md"].map((f) => fwd(path.join(inbox, f))) });
  check("Work files match their students by file name", m.matched.length === 3 && m.unmatched.length === 0, JSON.stringify(m.unmatched));
  // Odd spacing and a dash, to prove insertion is byte for byte.
  const thesis = "Your thesis needs one clear, arguable claim.  State it in the first paragraph.";
  const evid = "Support each claim with a source — and explain how it supports the claim.";
  await invoke("comment_save", { comment: { id: null, uses: 0, code: "thesis", title: "Thesis unclear", text: thesis, criterionId: null, levelId: null, tags: "" } });
  await invoke("comment_save", { comment: { id: null, uses: 0, code: "evid", title: "More evidence", text: evid, criterionId: null, levelId: null, tags: "" } });
  const students = await invoke("student_list");
  const id = Object.fromEntries(students.map((s) => [s.name.split(" ")[0], s.id]));
  await js("location.reload(), 1");
  await settle("document.querySelector('.course-name')?.textContent === 'E2E Course'");

  // Assignment page.
  await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.startsWith('Paper 1'))");
  await click("main button", "Paper 1");
  await settle("document.querySelector('main caption') !== null");
  check("The assignment page shows the steps, each with its state in words", await js("document.querySelectorAll('main .steps li').length === 5 && /graded/.test(document.querySelector('main .steps').innerText)"), await js("document.querySelector('main .steps')?.innerText"));
  check("The assignment page shows who is missing work", await js("document.querySelector('main caption')?.textContent.includes('4 students: 0 graded, 1 with no work file')"));

  // Grading by keyboard.
  await openGrading("Ada Lovelace");
  // The paper's own pages. Word makes them for a Word paper, so without Word the words are shown with the reason.
  const paged = await settle("document.querySelector('.pages[data-fitted] .sheet canvas')?.width > 300", 60000);
  if (paged) {
    const own = Buffer.from(await js(`const b=new Uint8Array(await window.__TAURI_INTERNALS__.invoke("work_pages", { workId: (await window.__TAURI_INTERNALS__.invoke("work_list", { assignmentId: ${a.id} })).find(w=>w.studentId===${id.Ada}).id })); return [b.length, String.fromCharCode(...b.slice(0,5))].join(' ')`));
    check("Word makes a Word paper's own pages", /^\d{4,} %PDF-$/.test(own.toString()), own.toString());
    check("A Word paper shows as its own pages with a margin for bubbles", await js("return document.querySelectorAll('.sheet').length > 0 && document.querySelector('.textLayer').textContent.length > 100 && document.querySelector('.paper') === null"));
    if (process.env.E2E_KEEP) { const shot = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(path.join(process.env.E2E_KEEP, "word-pages.png"), Buffer.from((shot.result ?? shot).data, "base64")); }
  } else console.log("NOTE  Word is not on this computer, so a Word paper's own pages were not checked:", await js("return document.querySelector('.viewer .notice')?.textContent"));
  // A computer without Word: the words show, with the reason.
  await js(`window.realFetch = window.fetch; window.fetch = (u, o) => /work_pages/.test(String(u)) ? Promise.resolve(new Response(JSON.stringify("Showing a Word paper's own pages needs Word on this computer."), { headers: { "Content-Type": "application/json", "Tauri-Response": "error" } })) : window.realFetch(u, o); return 1`);
  await openGrading("Ada Lovelace");
  await settle("document.querySelector('.viewer .notice') !== null", 20000);
  check("Without Word, a Word paper shows its words and says its layout is not exact", await js("return document.querySelector('.paper [data-para]') !== null && /needs Word on this computer.*without its fonts, spacing and page layout/.test(document.querySelector('.viewer .notice').textContent)"), await js("return document.querySelector('.viewer').innerText.slice(0,200)"));
  await js("window.fetch = window.realFetch; return 1");
  await openGrading("Ada Lovelace");
  await settle("document.querySelector('.pages[data-fitted]') !== null || document.querySelector('.viewer .notice') !== null", 60000);
  // The checks below work on the words alone; the choice is kept from student to student.
  await click(".reader-toolbar button", "Words only");
  await settle("document.querySelector('.paper [data-para]') !== null");

  check("Opening a student puts focus on the heading that names them", await js("document.activeElement.textContent === 'Grading: Ada Lovelace'"));
  await key("ArrowDown", "alt");
  check("Alt+Down with the rubric closed opens it on the first row", await js("document.activeElement.getAttribute('aria-label') === '1. Thesis, level'"), await js("document.activeElement.getAttribute('aria-label')"));
  for (const [k, move] of [["2", false], ["1", true], ["3", true], ["4", true]]) {
    if (move) await key("ArrowDown", "alt");
    await key(k);
  }
  await wait(500);
  const ada = await invoke("grade_get", { assignmentId: a.id, studentId: id.Ada });
  check("Number keys pick levels and the total matches hand arithmetic (4 + 5 + 3 + 1.5 = 13.5)", ada.total?.value === 13500 && (await js("document.querySelector('.grade-score').innerText")).startsWith("13.50 of 20"), JSON.stringify(ada.total));

  // Library comments, byte for byte.
  await key("k", "ctrl");
  check("Ctrl+K opens comment search", await js("document.activeElement.id === 'comment-search'"));
  const from = () => js("return document.querySelector('#evaluation-panel select[aria-label=\"Comments from\"]').value");
  const searchFor = (q) => js(`const s=document.querySelector('#comment-search'); s.value=${JSON.stringify(q)}; s.dispatchEvent(new Event('input')); return 1`);
  check("The Comments panel opens on the assignment's style", (await from()) === "s:APA Style" && (await js("return [...document.querySelectorAll('#evaluation-panel .comment-item')].every(b=>b.textContent.startsWith('APA Style'))")));
  await type("one clear, arguable claim");
  check("A search looks through every comment, and the menu says so", (await from()) === "all");
  await click("#evaluation-panel button", "/thesis");
  await wait(300);
  await searchFor("explain how it supports");
  await click("#evaluation-panel button", "/evid");
  await wait(800);
  await searchFor("");
  check("Clearing the search goes back to the style's comments", (await from()) === "s:APA Style");
  const add1 = (await invoke("grade_get", { assignmentId: a.id, studentId: id.Ada })).additional;
  check("Comments chosen from the library are inserted byte for byte", add1.includes(thesis) && add1.includes(evid), JSON.stringify(add1));
  const uses = (await invoke("comment_list")).filter((c) => c.code === "thesis" || c.code === "evid").map((c) => c.uses);
  check("Inserting a comment counts its use", uses.every((u) => u === 1), JSON.stringify(uses));
  // Subject and section menus.
  const pick = (sel, value) => js(`const s=document.querySelector('#evaluation-panel ${sel}'); s.value=${JSON.stringify(value)}; s.dispatchEvent(new Event('change')); return 1`);
  await pick('select[aria-label="Comments from"]', "s:APA Style");
  await pick('select[aria-label="Section"]', "Quotations and paraphrases");
  const apaList = await js("return [...document.querySelectorAll('#evaluation-panel .comment-item')].map(b=>b.textContent)");
  check("Comments, APA Style, Quotations and paraphrases lists that section's issues", apaList.length === 11 && apaList.some((t) => t.includes("A direct quotation lacks a page")) && apaList.every((t) => t.startsWith("APA Style › Quotations and paraphrases")), JSON.stringify(apaList.slice(0, 2)));
  await pick('select[aria-label="Comments from"]', "s:General");
  await pick('select[aria-label="Section"]', "Praise");
  const genList = await js("return [...document.querySelectorAll('#evaluation-panel .comment-item')].map(b=>b.textContent)");
  check("Comments, General, Praise lists the built-in praise comments", genList.length === 3 && genList.every((t) => t.startsWith("General › Praise")), JSON.stringify(genList));
  const gen = (await invoke("comment_list")).find((c) => c.catalogId === "GEN-001");
  check("The former starter comments are built in, under General with their own sections", gen?.code === "gen-001" && gen.section === "Thesis" && gen.title === "Strong thesis", JSON.stringify(gen));
  check("An APA 7 assignment does not offer the other styles' comments", await js("return ![...document.querySelectorAll('#evaluation-panel select[aria-label=\"Comments from\"] option')].some(o=>/MLA|Chicago|Turabian/.test(o.textContent))"));
  await pick('select[aria-label="Comments from"]', "all");
  // 710 built in and 2 of the course's own, less MLA's 41, Chicago's 123 and Turabian's 63.
  check("All comments lists every comment but the other styles', past the old limit of 200", (await js("return document.querySelectorAll('#evaluation-panel .comment-item').length")) === 485);

  // Style check and Citations.
  await railOpen("Style check");
  check("Style check names the assignment's style", await js("document.querySelector('#tool-heading').textContent === 'Style check: APA 7, student paper'"));
  await settle("/APA 7 review:/.test(document.querySelector('[role=status]').innerText)", 10000);
  const apaStatus = await statusText();
  check("The status gives the Style check and Citations counts separately", /\d+ items? in Style check and 3 items in Citations/.test(apaStatus), apaStatus);
  check("The Style check panel names the Citations count above its list", await js("const p=document.querySelector('#evaluation-panel'); const hint=[...p.querySelectorAll('.hint')].find(h=>h.textContent.includes('more in Citations')); const list=p.querySelector('.findings'); return !!hint && !!list && !!(hint.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING)"));
  await js("document.querySelector('#evaluation-panel .findings button.link').click(), 1");
  await wait(300);
  check("Choosing a finding selects its passage on the paper and says where", (await statusText()).startsWith("Selected in paragraph") && (await js("getSelection().toString().length > 0")), await statusText());
  await railOpen("Citations");
  check("Citations lists the 3 citation findings", await js("document.querySelector('#evaluation-panel').innerText.includes('3 items to review')"));
  await key("Escape");
  check("Escape closes the panel and returns focus to its toolbar button", await js("document.querySelector('#evaluation-panel').hidden && document.activeElement.closest('.evaluation-rail') !== null"));
  check("Nothing marked hidden is showing (Ada's screen)", (await shownHidden()).length === 0, JSON.stringify(await shownHidden()));

  // Comments and edits on the paper itself, as in Word.
  check("A Word paper shows with a comment margin and Comment and Edit buttons", await js("document.querySelector('.paper .bubbles') !== null && !document.querySelector('.paper-tools').hidden"));
  /** Selects characters start..end of the first long body paragraph, with focus on the paper, and returns that paragraph's index. */
  const selectIn = (start, end) => js(`
    const v=document.querySelector('.viewer'); v.focus();
    const p=[...document.querySelectorAll('.paper [data-para]')].find(e=>e.textContent.length>120 && e.tagName==='P');
    const w=document.createTreeWalker(p, NodeFilter.SHOW_TEXT); let n, k=0, r=document.createRange(), s=false;
    while((n=w.nextNode())){ if(n.parentElement.closest('[data-x]')) continue; const L=n.textContent.length;
      if(!s && ${start}<=k+L){ r.setStart(n, ${start}-k); s=true; } if(s && ${end}<=k+L){ r.setEnd(n, ${end}-k); break; } k+=L; }
    getSelection().removeAllRanges(); getSelection().addRange(r); await new Promise(x=>setTimeout(x,150)); return Number(p.dataset.para)`);
  const paraText = await js("[...document.querySelectorAll('.paper [data-para]')].find(e=>e.textContent.length>120 && e.tagName==='P').textContent");
  const firstWord = paraText.split(" ")[0];
  const para = await selectIn(0, firstWord.length);
  await key("Z");
  check("Typing over selected words opens a box to replace them, holding what was typed", await js(`document.activeElement.id === 'paper-input' && document.activeElement.value === 'Z' && document.querySelector('.popover label').textContent.startsWith('Replace')`), await js("document.activeElement.outerHTML"));
  await key("Backspace");
  await type("Overall");
  await key("Enter");
  await wait(700);
  let marks = await invoke("mark_list", { workId: (await invoke("work_list", { assignmentId: a.id })).find((w) => w.studentId === id.Ada).id });
  const adaWork = marks[0]?.workFileId;
  check("Enter saves the change as a tracked edit of exactly the selected words", marks.length === 1 && marks[0].quote === firstWord && marks[0].replacement === "Overall" && marks[0].paragraph === para, JSON.stringify(marks));
  check("The paper shows the old words struck through and the new ones underlined, with nothing in the margin", await js(`const p=document.querySelector('.paper [data-para="${para}"]'); return p.querySelector('del.t-del')?.textContent.includes(${JSON.stringify(firstWord)}) && p.querySelector('ins.t-ins')?.textContent.includes('Overall') && document.querySelectorAll('.bubble').length === 0`));
  check("Focus returns to the paper after saving", await js("document.activeElement.classList.contains('viewer')"));
  // Delete, then take it back.
  const words = paraText.split(" ");
  const s2 = words[0].length + 1 + words[1].length + 1;
  await selectIn(s2, s2 + words[2].length);
  await key("Delete");
  await wait(700);
  marks = await invoke("mark_list", { workId: adaWork });
  check("Delete with words selected deletes them as a tracked change", marks.length === 2 && marks.some((m) => m.replacement === "" && m.quote === words[2]) && (await js(`document.querySelectorAll('.bubble').length === 0 && [...document.querySelectorAll('[data-edit]')].some(e=>e.getAttribute('aria-label')===${JSON.stringify(`Deleted “${words[2]}”`)})`)), JSON.stringify(marks));
  await key("z", "ctrl");
  await wait(700);
  check("Ctrl+Z takes back the last edit", (await invoke("mark_list", { workId: adaWork })).length === 1);
  // An insertion, then the edits by keyboard: one Tab stop, Left and Right between them, Enter to open, Escape back to the edit.
  await selectIn(s2, s2);
  await key("q");
  await type("uite ");
  await key("Enter");
  await wait(700);
  marks = await invoke("mark_list", { workId: adaWork });
  check("Typing at a point inserts there as a tracked change", marks.length === 2 && marks.some((m) => m.quote === "" && m.start === s2 && m.replacement === "quite "), JSON.stringify(marks));
  check("The edits are one Tab stop", await js("document.querySelectorAll('[data-edit]').length === 2 && document.querySelectorAll('[data-edit][tabindex=\"0\"]').length === 1"));
  await js("document.querySelector('[data-edit][tabindex=\"0\"]').focus(), 1");
  await key("ArrowRight");
  check("Right moves to the next edit, which says what it did", await js("document.activeElement.getAttribute('aria-label') === 'Inserted “quite ”'"), await js("document.activeElement.outerHTML"));
  await key("Enter");
  check("Enter on an edit opens it to change or take back", await js("document.activeElement.id === 'paper-input' && document.activeElement.value === 'quite ' && document.querySelector('.popover').innerText.includes('Take back this edit')"));
  await key("Escape");
  check("Escape returns to the edit", await js("document.activeElement.dataset.edit !== undefined && !document.querySelector('.popover')"));
  await js("getSelection().removeAllRanges(); document.activeElement.click(); return 1");
  await click(".popover button", "Take back this edit");
  await wait(700);
  check("Clicking an edit and choosing Take back this edit removes it", (await invoke("mark_list", { workId: adaWork })).length === 1 && (await js("!document.querySelector('.popover')")));
  // A library comment goes on the selected words.
  await selectIn(s2, s2 + words[2].length);
  await railOpen("Comments");
  await pick('select[aria-label="Comments from"]', "mine");
  check("With words selected on the paper, the Comments panel says comments go there", (await js("document.querySelector('.target-line').innerText")).includes(`Goes on the paper: the selected words “${words[2]}”`), await js("document.querySelector('.target-line').innerText"));
  await click("#evaluation-panel button", "/evid");
  await wait(800);
  marks = await invoke("mark_list", { workId: adaWork });
  const onPaper = marks.find((m) => m.replacement === null);
  check("A library comment goes on the selected words, byte for byte, as a numbered bubble", onPaper?.note === evid && onPaper.quote === words[2] && (await js(`[...document.querySelectorAll('.bubble .note')].some(n=>n.textContent===${JSON.stringify(evid)}) && [...document.querySelectorAll('.bubble-head')].some(b=>b.textContent==='Comment 1')`)), JSON.stringify(marks));
  check("The Comments panel confirms where the comment went", await js("document.querySelector('#evaluation-panel .added')?.textContent.startsWith('Put on the paper')"));
  await key("Escape");
  // Ctrl+Alt+M comments on the selection; a slash code expands; Ctrl+Enter posts and stays on this student.
  const s3 = paraText.length - 12;
  await selectIn(s3, s3 + 5);
  await key("m", "ctrl", "alt");
  check("Ctrl+Alt+M opens a comment box on the selected words", await js("document.activeElement.id === 'paper-input' && document.activeElement.classList.contains('rich-box')"));
  await type("Good point. /thesis");
  await key(" ");
  await key("Enter", "ctrl");
  await wait(800);
  marks = await invoke("mark_list", { workId: adaWork });
  check("A slash code in a paper comment becomes the library comment, and Ctrl+Enter posts it", marks.some((m) => m.note === `Good point. ${thesis}`), JSON.stringify(marks.map((m) => m.note)));
  check("Ctrl+Enter in a paper comment does not move to the next student", await js("document.querySelector('h1').textContent === 'Grading: Ada Lovelace'"));
  check("Clicking a highlighted passage focuses its bubble", await js("document.querySelector('.paper .c-span').click(); return document.activeElement.classList.contains('bubble')"));
  check("Nothing marked hidden is showing (Ada's paper)", (await shownHidden()).length === 0, JSON.stringify(await shownHidden()));

  // Audio, timed comments and slash codes.
  await key("ArrowRight", "alt");
  await settle("document.querySelector('h1')?.textContent === 'Grading: Bo Chen' && document.querySelector('audio') !== null");
  await settle("document.querySelector('audio').readyState >= 1");
  const audio = await js("const p=document.querySelector('audio'); p.muted=true; await p.play().catch(()=>{}); for (let t=0; t<10000 && !(p.currentTime>0.5); t+=100) await new Promise(r=>setTimeout(r,100)); p.pause(); return [p.duration, p.currentTime, p.error?.code ?? null]");
  check("Audio work plays in the grading screen", Math.round(audio[0]) === 20 && audio[1] > 0.5 && audio[2] === null, JSON.stringify(audio));
  await js("document.querySelector('audio').currentTime = 12.4, 1");
  await key("t", "alt");
  check("Alt+T starts a timed line in Additional comments", await js("document.activeElement.id === 'additional' && document.activeElement.value.endsWith('[00:12] ')"), await js("document.activeElement.value"));
  await type("/evid");
  await key(" ");
  await wait(800);
  const boAdd = (await invoke("grade_get", { assignmentId: a.id, studentId: id.Bo })).additional;
  check("A slash code typed after the time becomes the library comment, byte for byte", boAdd === `[00:12] ${evid}`, JSON.stringify(boAdd));
  await type(" /APA-104");
  await key(" ");
  await wait(800);
  const boAdd2 = (await invoke("grade_get", { assignmentId: a.id, studentId: id.Bo })).additional;
  check("A catalog ID typed as a shortcut inserts the built-in comment, byte for byte", boAdd2 === `[00:12] ${evid} ${apa104.text}`, JSON.stringify(boAdd2));
  check("The timed comment list jumps the player", await js("const b=[...document.querySelectorAll('button')].find(x=>x.textContent.startsWith('00:12')); document.querySelector('audio').currentTime=0; b.click(); await new Promise(r=>setTimeout(r,300)); return Math.abs(document.querySelector('audio').currentTime-12.4)<0.6"));

  // Moving between students quickly leaves exactly one grading screen.
  await js("document.activeElement.blur(), 1");
  for (const k of ["ArrowRight", "ArrowLeft", "ArrowRight", "ArrowRight", "ArrowLeft", "ArrowRight"]) await key(k, "alt");
  await wait(2500);
  const hs = await heading();
  check("Quick Alt+Right and Alt+Left leave exactly one grading screen", hs.length === 1 && (await js("document.querySelectorAll('main').length")) === 1, JSON.stringify(hs));
  check("The student list agrees with the heading", await js("const s=document.querySelector('.student-nav select'); return document.querySelector('h1').textContent === 'Grading: ' + s.selectedOptions[0].textContent"));
  check("Media in a screen that was left is not still playing", await js("[...document.querySelectorAll('audio,video')].every(m=>m.paused)"));

  // The comment library: built-in comments by subject, the course's own edits marked in words.
  await key("4", "alt");
  await settle("document.querySelector('h1')?.textContent === 'Comment library'");
  const libText = await js("return document.querySelector('main').innerText");
  check("The library shows built-in comments with subject, section and ID", libText.includes("Built-in · APA Style › Quotations and paraphrases · APA-104") && /710 built-in and 2 of your own/.test(libText), libText.slice(0, 300));
  check("The library has no separate button to add starter comments", !libText.includes("Add the starter comments"));
  const own = (await invoke("comment_list")).find((c) => c.catalogId === "ARG-001");
  await invoke("comment_save", { comment: { ...own, text: own.text + " Rewritten for this course." } });
  await js("document.querySelector('h1').textContent = 'reloading', 1");
  await key("4", "alt");
  await settle("document.querySelector('h1')?.textContent === 'Comment library' && document.querySelectorAll('main select').length > 0", 15000);
  await js("const s=document.querySelector('.lib-filters select'); s.value='s:Argument'; s.dispatchEvent(new Event('change')); return 1");
  check("A built-in comment edited for the course says so in words and can be restored", await js("const t=[...document.querySelectorAll('main tbody')].at(-1).innerText; return t.includes('Edited for this course') && t.includes('Restore the built-in text')"));
  check("Built-in comments offer no Delete", await js("return ![...document.querySelectorAll('main tbody tr')].some(r=>r.innerText.includes('ARG-001') && [...r.querySelectorAll('button')].some(b=>b.textContent==='Delete'))"));

  // A Markdown paper typed one paragraph per line.
  await openGrading("Dee Evans");
  await railOpen("Citations");
  await settle("/APA 7 review:/.test(document.querySelector('[role=status]').innerText)", 10000);
  check("A clean paper typed one paragraph per line has no findings", /0 items in Style check and 0 items in Citations/.test(await statusText()), await statusText());
  check("The clean paper keeps its paragraphs", (await js("document.querySelectorAll('.paper [data-para]').length")) > 15);
  await key("Escape");
  for (const k of ["1", "1", "2", "1"]) { await key("ArrowDown", "alt"); await key(k); }
  await wait(600);
  check("Dee's total matches hand arithmetic (5 + 5 + 4 + 5 = 19)", (await invoke("grade_get", { assignmentId: a.id, studentId: id.Dee })).total?.value === 19000);

  // Cy has no work.
  await openGrading("Cy Diaz");
  check("A student with no work file says so", await js("document.querySelector('.work-viewer').innerText.includes('No work file for this student yet')"));

  // An MLA assignment: its own review (here of a paper written in APA style), with MLA comments, in the panels and the Word copy.
  const asMla = { ...(await invoke("assignment_list")).find((x) => x.id === a.id), style: "mla9" };
  await invoke("assignment_update", { assignment: asMla });
  await openGrading("Ada Lovelace");
  const railNames = () => js("return [...document.querySelectorAll('.evaluation-rail button')].map(b=>b.textContent.trim())");
  const mlaRail = await railNames();
  check("An MLA 9 assignment has Style check and Citations", mlaRail.includes("Style check") && mlaRail.includes("Citations"), JSON.stringify(mlaRail));
  await railOpen("Style check");
  await settle("document.querySelector('.apa-findings')?.innerText.includes('to review')", 30000);
  const mlaItems = await js("return [...document.querySelectorAll('.apa-findings li')].filter(l=>l.offsetParent).map(l=>l.textContent)");
  check("Style check for MLA 9 reviews the paper and finds the APA-style citations", (await js("document.querySelector('#tool-heading').textContent === 'Style check: MLA 9'")) && mlaItems.some((t) => t.includes("gives a year, as APA does") && t.includes("Insert MLA-009")), JSON.stringify(mlaItems.slice(0, 6)));
  check("Every MLA finding offers a built-in MLA comment", mlaItems.length > 0 && mlaItems.every((t) => /Insert MLA-0\d\d/.test(t)), JSON.stringify(mlaItems.filter((t) => !/Insert MLA-/.test(t))));
  check("MLA 9 calls the reference list label wrong", mlaItems.some((t) => t.includes("MLA labels the list \"Works Cited\"")));
  const mlaFound = await invoke("mla_review", { workId: (await invoke("work_list", { assignmentId: a.id })).find((w) => w.originalName === "Lovelace_Ada_paper.docx").id });
  check("No APA rule turns up in an MLA review", mlaFound.length > 0 && mlaFound.every((f) => f.rule.startsWith("mla.")));
  fs.mkdirSync(path.join(exports, "mla"), { recursive: true });
  const mlaWord = await invoke("export_annotated", { assignmentId: a.id, folder: fwd(path.join(exports, "mla")), author: "E2E Grader", includeApa: true, studentIds: null });
  check("The Word copy of an MLA paper carries the MLA findings, with their fixes as tracked changes, and holds none back", mlaWord.files.length === 1 && mlaWord.changes > 1 && mlaWord.comments > 1 && mlaWord.apaHeld === 0, JSON.stringify(mlaWord));
  // Chicago 18 and Turabian 10, each in both citation systems: their own review, with their own manual's comments.
  const adaPaper = (await invoke("work_list", { assignmentId: a.id })).find((w) => w.originalName === "Lovelace_Ada_paper.docx").id;
  for (const [sid, label, prefix, code, command] of [
    ["chicago18", "Chicago 18, notes and bibliography", "cms.", "CHI", "chicago_review"],
    ["chicago18ad", "Chicago 18, author-date", "cms.", "CHI", "chicago_review"],
    ["turabian10", "Turabian 10, notes and bibliography", "tur.", "TUR", "turabian_review"],
    ["turabian10ad", "Turabian 10, author-date", "tur.", "TUR", "turabian_review"],
  ]) {
    await invoke("assignment_update", { assignment: { ...asMla, style: sid } });
    await openGrading("Ada Lovelace");
    const rail = await railNames();
    // The tool stays open from student to student, and its review runs on the paper shown; open it only if it is closed.
    await js("const b=[...document.querySelectorAll('.evaluation-rail button')].find(x=>x.textContent.includes('Style check')); if(b.getAttribute('aria-expanded')!=='true') b.click(); return 1");
    await settle("document.querySelector('.apa-findings')?.innerText.includes('to review')", 30000);
    const items = await js("return [...document.querySelectorAll('.apa-findings li')].filter(l=>l.offsetParent).map(l=>l.textContent)");
    check(`Style check for ${label} reviews the paper, with Citations beside it`, rail.includes("Citations") && (await js(`document.querySelector('#tool-heading').textContent === 'Style check: ${label}'`)) && items.length > 0, JSON.stringify([rail, items.slice(0, 3)]));
    check(`Every ${label} finding offers a built-in ${code} comment`, items.every((t) => new RegExp(`Insert ${code}-\\d{3}`).test(t)), JSON.stringify(items.filter((t) => !t.includes(`Insert ${code}-`))));
    const found = await invoke(command, { workId: adaPaper });
    check(`No other style's rule turns up in a ${label} review`, found.length > 0 && found.every((f) => f.rule.startsWith(prefix) && f.message.includes("(section")), JSON.stringify(found.map((f) => f.rule)));
    if (sid === "chicago18" || sid === "turabian10ad") {
      // This APA-style paper cites in author-date form, which a notes assignment notices.
      if (sid === "chicago18") check("A notes-and-bibliography assignment notices author-date citations", found.some((f) => f.rule === "cms.system.author-date"), JSON.stringify(found.map((f) => f.rule)));
      fs.mkdirSync(path.join(exports, sid), { recursive: true });
      const word = await invoke("export_annotated", { assignmentId: a.id, folder: fwd(path.join(exports, sid)), author: "E2E Grader", includeApa: true, studentIds: null });
      check(`The Word copy of a ${label} paper carries its findings and holds none back`, word.files.length === 1 && word.comments > 1 && word.apaHeld === 0, JSON.stringify(word));
    }
  }
  await invoke("assignment_update", { assignment: { ...asMla, style: "none" } });
  await openGrading("Ada Lovelace");
  const noRail = await railNames();
  check("An assignment with no style has no style button", noRail.length === 5 && !noRail.includes("Style check"), JSON.stringify(noRail));
  // A professional APA 7 paper is checked as one.
  await invoke("assignment_update", { assignment: { ...asMla, style: "apa7pro" } });
  const adaFile = (await invoke("work_list", { assignmentId: a.id })).find((w) => w.studentId === id.Ada).id;
  const asPro = (await invoke("apa_review", { workId: adaFile })).map((f) => f.rule);
  await invoke("assignment_update", { assignment: { ...asMla, style: "apa7" } });
  const asStudent = (await invoke("apa_review", { workId: adaFile })).map((f) => f.rule);
  check("A professional APA 7 paper needs an author note, abstract and running head; a student paper does not", ["paper.author-note", "paper.abstract-missing", "header.running-head"].every((r) => asPro.includes(r) && !asStudent.includes(r)), JSON.stringify([asPro, asStudent]));
  check("A Word paper with no page number in its header is told so", asStudent.includes("header.page-number"), JSON.stringify(asStudent));
  await click("header button", "Assignments");
  await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.startsWith('Paper 1'))");
  await click("main button", "Paper 1");
  await settle("document.querySelector('main details.panel') !== null");
  const boxes = () => js("return [...document.querySelectorAll('main details.panel label.check')].map(l=>l.textContent.trim())");
  check("An APA 7 student assignment can ask for an abstract and a running head", (await boxes()).filter((t) => t.startsWith("Students must include")).length === 2, JSON.stringify(await boxes()));
  await js("const l=[...document.querySelectorAll('main details.panel label.check')].find(x=>x.textContent.includes('an abstract')); l.querySelector('input').click(); return 1");
  await wait(600);
  check("Asking for an abstract is saved and checked", (await invoke("apa_review", { workId: adaFile })).some((f) => f.rule === "paper.abstract-missing"));

  // Grammar check, on a second file of Ada's that is taken away again afterwards.
  const [gw] = await invoke("work_add", { assignmentId: a.id, studentId: id.Ada, paths: [fwd(path.join(inbox, "Lovelace_Ada_grammar.docx"))] });
  await openGrading("Ada Lovelace");
  await js(`document.querySelector('.file-tabs button[data-work="${gw.id}"]').click(), 1`);
  await settle("document.querySelector('.paper')?.textContent.includes('could of')");
  await railOpen("Grammar check");
  const gItems = () => js("return [...document.querySelectorAll('.grammar-findings li')].map(l=>l.textContent)");
  await settle("document.querySelectorAll('.grammar-findings li').length > 0", 30000);
  const g0 = await gItems();
  check("Grammar check lists each slip with a correction, and changes nothing by itself", g0.length === 6 && ["could have", "than", "a", "received"].every((w, i) => g0[i].includes(`Suggested: ${w}`)) && (await invoke("mark_list", { workId: gw.id })).length === 0, JSON.stringify(g0));
  const gPress = async (i, name) => { await js(`const b=[...document.querySelectorAll('.grammar-findings li')][${i}].querySelectorAll('button'); [...b].find(x=>x.textContent.startsWith(${JSON.stringify(name)})).click(); return 1`); await wait(700); };
  check("The built-in checks find a vague “This” and a sentence ending in “it”, each with its Grammar comment", g0[4].startsWith("“This shows”") && g0[4].includes("Comment GR-017") && g0[5].startsWith("“it”") && g0[5].includes("Comment GR-016"), JSON.stringify(g0.slice(4)));
  await gPress(0, "“could of”");
  check("Choosing a grammar passage selects it on the paper", (await js("getSelection().toString()")) === "could of", await js("getSelection().toString()"));
  await gPress(0, "Make the edit");
  let gMarks = await invoke("mark_list", { workId: gw.id });
  check("Make the edit puts a tracked edit on the paper and moves focus to the next suggestion", gMarks.length === 1 && gMarks[0].quote === "could of" && gMarks[0].replacement === "could have" && gMarks[0].note === "" && (await js("document.querySelector('.paper ins.t-ins')?.textContent.includes('could have') && document.activeElement === document.querySelector('.grammar-findings li button')")), JSON.stringify(gMarks));
  await gPress(0, "Comment GR-123");
  gMarks = await invoke("mark_list", { workId: gw.id });
  const gr123 = (await invoke("comment_list")).find((c) => c.catalogId === "GR-123");
  check("Comment puts the Grammar comment beside the words, byte for byte, and counts one use", gMarks.some((m) => m.quote === "then" && m.note === gr123.text && m.replacement === null) && gr123.uses === 1, JSON.stringify(gMarks));
  await gPress(0, "Dismiss");
  // A check of the course's own, offering one of its own comments.
  const thesisId = (await invoke("comment_list")).find((c) => c.code === "thesis").id;
  const ownCheck = await invoke("check_save", { check: { id: null, kind: "phrase", words: "clear trend", commentId: thesisId, builtin: null, enabled: true } });
  await click(".tool-content button", "Check again");
  await settle("document.querySelectorAll('.grammar-findings li').length === 4", 30000);
  const g1 = await gItems();
  check("Settled and dismissed suggestions stay away when the paper is checked again", g1.length === 4 && g1[0].includes("received"), JSON.stringify(g1));
  check("A misspelling offers the edit and no comment", g1[0].includes("Make the edit") && !g1[0].includes("Comment"), g1[0]);
  check("A check of the course's own offers its own comment by shortcut", g1[2].startsWith("“clear trend”") && g1[2].includes("Comment /thesis"), JSON.stringify(g1));
  await gPress(2, "Comment /thesis");
  check("Its comment goes beside the words, byte for byte", (await invoke("mark_list", { workId: gw.id })).some((m) => m.quote === "clear trend" && m.note === thesis));
  for (let k = 0; k < 3; k++) await gPress(0, "Dismiss");
  check("After the last suggestion the panel says so and keeps focus", await js("document.querySelector('.grammar-findings').innerText.includes('No suggestions left') && document.activeElement.textContent === '0 suggestions'"));
  check("Nothing marked hidden is showing (Grammar check)", (await shownHidden()).length === 0, JSON.stringify(await shownHidden()));
  // Writing patterns, on the same file: says it is not an AI detector, and offers advice that says a pattern shows nothing.
  await railOpen("Writing patterns");
  await settle("document.querySelectorAll('.patterns-findings li').length > 0 || document.querySelector('.patterns-findings')?.innerText.includes('No patterns')", 30000);
  const p0 = await js("return [...document.querySelectorAll('.patterns-findings li')].map(l=>l.textContent)");
  check("Writing patterns says plainly that it is not an AI detector", await js("[...document.querySelectorAll('.tool-content .notice')].some(n=>n.offsetParent && n.textContent.startsWith('This is not an AI detector.') && n.textContent.includes('academic dishonesty'))"));
  check("Writing patterns finds a claim about research with no citation", p0.length === 1 && p0[0].startsWith("“Studies show”") && p0[0].includes("no citation"), JSON.stringify(p0));
  await js("[...document.querySelector('.patterns-findings li').querySelectorAll('button')].find(x=>x.textContent==='Comment').click(), 1");
  await wait(700);
  check("Its comment goes on the paper and says the pattern does not show AI use", (await invoke("mark_list", { workId: gw.id })).some((m) => m.quote === "Studies show" && m.note.startsWith("This type of writing is commonly associated with AI writing and AI editing. That does not show that AI was used.")));
  check("After the last pattern the panel says finding none proves nothing", await js("document.querySelector('.patterns-findings').innerText.includes('says nothing either way')"));
  check("Nothing marked hidden is showing (Writing patterns)", (await shownHidden()).length === 0, JSON.stringify(await shownHidden()));
  // A pattern of the course's own: found on Read again, and its comment is Grade's opening, then the instructor's advice.
  const [lead, pats] = await invoke("pattern_list");
  check("A course has the nine writing patterns", pats.length === 9 && pats.every((x) => x.builtin && x.enabled));
  const ownPat = await invoke("pattern_save", { pattern: { id: null, builtin: null, words: "helps memory", advice: "Show the numbers behind it.", enabled: true } });
  await js("[...document.querySelectorAll('.tool-content button')].find(b=>b.offsetParent && b.textContent==='Read again').click(), 1");
  await settle("[...document.querySelectorAll('.patterns-findings li')].some(l=>l.textContent.includes('of your own'))", 30000);
  const p1 = await js("return [...document.querySelectorAll('.patterns-findings li')].map(l=>l.textContent)");
  check("Writing patterns finds a pattern of the course's own", p1.length === 1 && p1[0].includes("A pattern of your own: “helps memory”"), JSON.stringify(p1));
  await js("[...document.querySelector('.patterns-findings li').querySelectorAll('button')].find(x=>x.textContent==='Comment').click(), 1");
  await settle("document.querySelector('.patterns-findings').innerText.includes('says nothing either way')");
  check("Its comment opens with Grade's words, then the instructor's advice", (await invoke("mark_list", { workId: gw.id })).some((m) => m.quote === "helps memory" && m.note === `${lead} Show the numbers behind it.`));
  await railOpen("Grammar check");
  await js("document.querySelector('.file-tabs button').click(), 1");
  await settle("document.querySelectorAll('.grammar-findings li').length > 0", 30000);
  check("Another file opened beside the panel is checked too", (await gItems()).length > 0);
  await click("header button", "Comment library");
  await settle("document.querySelector('#checks-heading') !== null");
  const checkRows = await js("return [...document.querySelectorAll('section[aria-labelledby=checks-heading] tbody tr')].map(r=>[r.querySelector('select').value, r.querySelector('input[type=text]').value, !!r.querySelector('button.danger')])");
  check("The Comments page lists the built-in checks (no Delete) and the course's own", checkRows.length === 5 && checkRows.slice(0, 4).every((r) => !r[2]) && checkRows[4][0] === "phrase" && checkRows[4][1] === "clear trend" && checkRows[4][2], JSON.stringify(checkRows));
  const patRows = await js("return [...document.querySelectorAll('section[aria-labelledby=patterns-heading] tbody tr')].map(r=>[r.querySelector('input[type=text]')?.value ?? null, r.querySelector('textarea')?.value ?? null, !!r.querySelector('button.danger')])");
  check("The Comments page lists the nine patterns (no Delete) and the course's own with its advice", patRows.length === 10 && patRows.slice(0, 9).every((r) => r[0] === null && !r[2]) && patRows[9][0] === "helps memory" && patRows[9][1] === "Show the numbers behind it." && patRows[9][2], JSON.stringify(patRows));
  check("The patterns section says it is not an AI detector", await js("document.querySelector('section[aria-labelledby=patterns-heading] .hint').textContent.startsWith('This is not an AI detector.')"));
  await invoke("pattern_delete", { id: ownPat.id });
  await js("document.querySelector('input[aria-label=\"Use check 1\"]').click(), 1");
  await wait(600);
  check("Switching a built-in check off is saved", (await invoke("check_list"))[0].enabled === false);
  await js("document.querySelector('input[aria-label=\"Use check 1\"]').click(), 1");
  await wait(600);
  check("Nothing marked hidden is showing (Comments page)", (await shownHidden()).length === 0, JSON.stringify(await shownHidden()));
  await invoke("check_delete", { id: ownCheck.id });
  await invoke("work_remove", { id: gw.id });

  // Comments kept with the assignment: added on its page, first in the list while grading, never put in by themselves.
  const toPaper1 = async () => {
    await click("header button", "Assignments");
    await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.startsWith('Paper 1'))");
    await click("main button", "Paper 1");
    await settle("document.querySelector('#assignment-comments') !== null");
    await js("document.querySelector('#assignment-comments').open = true, 1");
    await wait(300);
  };
  const setIn = (label, value) => js(`const l=[...document.querySelectorAll('dialog.dlg label')].find(x=>x.textContent===${JSON.stringify(label)}); const c=document.getElementById(l.htmlFor); c.value=${JSON.stringify(value)}; return 1`);
  const chooseIn = (label, text) => js(`const l=[...document.querySelectorAll('dialog.dlg label')].find(x=>x.textContent===${JSON.stringify(label)}); const c=document.getElementById(l.htmlFor); const o=[...c.options].find(x=>x.textContent===${JSON.stringify(text)}); if(!o) return false; c.value=o.value; return true`);
  const ownRows = () => js("return [...document.querySelectorAll('#assignment-comments tbody tr')].map(r=>[...r.cells].slice(0,3).map(c=>c.textContent))");
  await toPaper1();
  check("The assignment page has a section for the assignment's own comments, empty at first", await js("const d=document.querySelector('#assignment-comments'); return d.querySelector('summary').textContent.endsWith('(0)') && d.innerText.includes('None yet')"));
  const ownText = "  Tie this source to your claim — in your own words.  ";
  await click("#assignment-comments button", "New comment…");
  await settle("document.querySelector('dialog.dlg') !== null");
  await setIn("Comment text", "Ada needs a source here.");
  await click("dialog.dlg button", "Save");
  await wait(500);
  check("A comment that names a student is not saved without a warning", await js("return document.querySelector('dialog.dlg [role=alert].notice')?.textContent.includes('may name a student on the roster: Ada.')") && (await invoke("assignment_comments", { assignmentId: a.id })).length === 0);
  await setIn("Comment text", ownText);
  await setIn("Shortcut code", "thesis");
  const tiedOk = await chooseIn("Goes with", "Evidence B. Integration / Developing");
  await click("dialog.dlg button", "Save");
  await settle("document.querySelectorAll('#assignment-comments tbody tr').length === 1");
  const own1 = await invoke("assignment_comments", { assignmentId: a.id });
  check("A new comment is kept with the assignment exactly as typed, with its rubric row, even when the library uses its shortcut", tiedOk && own1.length === 1 && own1[0].text === ownText && own1[0].code === "thesis" && (await ownRows())[0][2] === "Evidence B. Integration, Developing", JSON.stringify([own1, await ownRows()]));
  check("After saving, focus is back in the section", await js("document.activeElement.closest('#assignment-comments') !== null"));
  await invoke("comment_save", { comment: { id: null, uses: 0, code: "", title: "Second", text: "Any row comment.", criterionId: null, levelId: null, tags: "", assignmentId: a.id } });
  await toPaper1();
  await js("document.querySelector('#assignment-comments [data-focus^=up-]:not([disabled])').click(), 1");
  await settle("document.querySelector('#assignment-comments tbody tr').textContent.includes('Second')");
  check("Up moves a comment up its list and keeps focus on it", (await invoke("assignment_comments", { assignmentId: a.id }))[0].title === "Second" && await js("document.activeElement.getAttribute('aria-label') === 'Move Second down'"), await js("document.activeElement.getAttribute('aria-label')"));
  check("The library does not list the assignment's comments", !(await invoke("comment_list")).some((c) => c.text === ownText));
  check("Nothing marked hidden is showing (assignment comments)", (await shownHidden()).length === 0, JSON.stringify(await shownHidden()));

  await openGrading("Cy Diaz");
  await railOpen("Rubric");
  const integration = rubric.criteria[1].subrows[1];
  await js(`const s=document.querySelector('#evaluation-panel [data-row="${rubric.criteria[1].id}:${integration.id}"] select'); s.focus(); s.value="${integration.levels[2].id}"; s.dispatchEvent(new Event('change')); return 1`);
  await wait(600);
  const cyRow = async () => (await invoke("grade_get", { assignmentId: a.id, studentId: id.Cy })).rows.find((r) => r.subrowId === integration.id);
  check("Picking the level an assignment's comment goes with does not put the comment in", (await cyRow())?.comment === "" && (await cyRow())?.score === 3000, JSON.stringify(await cyRow()));
  await js(`document.querySelector('#evaluation-panel [data-row="${rubric.criteria[1].id}:${integration.id}"] .rich-box').focus(), 1`);
  await railOpen("Comments");
  const ownList = await js("return [...document.querySelectorAll('#evaluation-panel .comment-item')].map(b=>b.textContent)");
  check("Grading opens on This assignment, with the comment for this level first", (await from()) === "own" && ownList.length === 2 && ownList[0].startsWith("Matches this row") && ownList[0].includes("own words") && !ownList[1].includes("Matches"), JSON.stringify(ownList));
  await click("#evaluation-panel .comment-item", "own words");
  await wait(800);
  check("Choosing it puts it in the row's comment byte for byte", (await cyRow())?.comment === ownText, JSON.stringify(await cyRow()));
  await railOpen("Rubric");
  await js(`const t=document.querySelector('#evaluation-panel [data-row="${rubric.criteria[0].id}:0"] .rich-box'); t.focus(); t.value=''; return 1`);
  await type("/thesis");
  await key("Enter");
  await wait(800);
  check("A shortcut both use gives the assignment's comment", await js(`return document.querySelector('#evaluation-panel [data-row="${rubric.criteria[0].id}:0"] .rich-box').value`) === ownText);
  await js(`[...document.querySelectorAll('#evaluation-panel [data-row="${rubric.criteria[0].id}:0"] button')].find(b=>b.textContent==='Save for this assignment').click(), 1`);
  await settle("document.querySelector('dialog.dlg') !== null");
  await setIn("Comment text", "Saved while grading.");
  await click("dialog.dlg button", "Save");
  await settle("document.querySelector('dialog.dlg') === null");
  await wait(400);
  const saved = (await invoke("assignment_comments", { assignmentId: a.id })).find((c) => c.text === "Saved while grading.");
  check("Save for this assignment keeps a comment with its row while grading", saved?.criterionId === rubric.criteria[0].id, JSON.stringify(saved));
  check("Nothing marked hidden is showing (grading with the assignment's comments)", (await shownHidden()).length === 0, JSON.stringify(await shownHidden()));
  // Cy's row is cleared, so the exports below count the same students as before.
  for (const r of (await invoke("grade_get", { assignmentId: a.id, studentId: id.Cy })).rows) {
    await invoke("grade_set_comment", { assignmentId: a.id, studentId: id.Cy, criterionId: r.criterionId, subrowId: r.subrowId, text: "" });
    await invoke("grade_set_score", { assignmentId: a.id, studentId: id.Cy, criterionId: r.criterionId, subrowId: r.subrowId, levelId: null, score: null });
  }

  // An assignment copied from another, locked course.
  const last = path.join(work, "last term");
  await invoke("course_create", { dir: fwd(last), name: "Last term" });
  const r2 = await invoke("rubric_save", { rubric: { id: null, name: "Speech rubric", weighted: false, criteria: [{ id: null, title: "Delivery", description: "", max: 5000, weight: null, levels: lv(5000), subrows: [] }] } });
  const sp = await invoke("assignment_create", { name: "Speech 1", rubricId: r2.id });
  await invoke("assignment_update", { assignment: { ...sp, style: "none", rounding: "whole", lmsColumn: "Speech 1 (77)" } });
  await invoke("comment_save", { comment: { id: null, uses: 0, code: "pace", title: "Pace", text: "Slow down.  Breathe.", criterionId: r2.criteria[0].id, levelId: r2.criteria[0].levels[2].id, tags: "", assignmentId: sp.id } });
  await invoke("course_lock", { passphrase: "synthetic test phrase 43" });
  await invoke("course_open", { dir: fwd(course), passphrase: null });
  await js("location.reload(), 1");
  await settle("document.querySelector('.course-name')?.textContent === 'E2E Course'");
  await click("header button", "Assignments");
  await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.includes('Copy assignments from another course'))");
  const offered = await invoke("assignment_other_course", { path: fwd(last) });
  // The folder picker cannot be scripted: the dialog that follows it is opened with what the picker would have led to.
  await js(`import("/src/views/assignmentcomments.ts").then((m) => m.chooseAssignments(${JSON.stringify(offered)})), 1`);
  await settle("document.querySelector('dialog.dlg') !== null");
  check("Another course's assignments are offered with their rubric and number of comments, without its passphrase", await js("document.querySelector('dialog.dlg').innerText.includes('Speech 1 (Speech rubric, 1 comment)')"));
  await click("dialog.dlg button", "Copy the chosen assignments");
  await settle("document.querySelector('h1')?.textContent === 'Speech 1'");
  const copied = (await invoke("assignment_list")).find((x) => x.name === "Speech 1");
  const copiedComments = await invoke("assignment_comments", { assignmentId: copied.id });
  const copiedRubric = await invoke("rubric_get", { id: copied.rubricId });
  check("The copy has the settings, the rubric and the comment beside the same level, and no gradebook column", copied.style === "none" && copied.rounding === "whole" && copied.lmsColumn === "" && copiedComments.length === 1 && copiedComments[0].text === "Slow down.  Breathe." && copiedComments[0].levelId === copiedRubric.criteria[0].levels[2].id, JSON.stringify([copied, copiedComments]));
  check("The copied assignment opens with its comment counted", await settle("document.querySelector('#assignment-comments summary')?.textContent.endsWith('(1)')"));
  check("No student came along", (await invoke("student_list")).length === 4);

  // An annotated bibliography with APA sources in a template of the instructor's own, handed in as a PDF.
  const lines = [
    [200, "Sleep and Learning"], [72, "Topic: How sleep helps students"],
    [72, "Citation: Adams, R. T. (2021). Sleep and memory in college."], [108, "Journal of Samples, 12(3), 45-60. doi:10.1234/abcd"],
    [72, "Summary:"], [72, "Adams (2021) studied students. Dunn (2017) is not listed."],
    [72, "Citation: Cole, M., and Baker, L. (2019). Naps. Sample Press."],
    [72, "Summary:"], [72, "This book explains how naps help younger students."],
  ];
  fs.writeFileSync(path.join(inbox, "bibliography.pdf"), courierPdf(lines));
  const bib = await invoke("assignment_create", { name: "Bibliography", rubricId: rubric.id });
  const [bibFile] = await invoke("work_add", { assignmentId: bib.id, studentId: id.Ada, paths: [fwd(path.join(inbox, "bibliography.pdf"))] });
  const plain = (await invoke("apa_review", { workId: bibFile.id })).map((f) => f.rule);
  check("A PDF is reviewed from its words", plain.includes("refs.missing-list"), JSON.stringify(plain));
  await click("header button", "Assignments");
  await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.startsWith('Bibliography'))");
  await click("main button", "Bibliography");
  await settle("document.querySelector('.style-parts') !== null");
  await js("document.querySelector('.style-parts').closest('details').open = true, 1");
  for (const label of ["Page layout", "Title page and abstract", "Annotated bibliography"]) {
    await js(`[...document.querySelectorAll('label.check')].find(l=>l.textContent.trim().startsWith(${JSON.stringify(label)})).querySelector('input').click(), 1`);
    await wait(250);
  }
  const bib2 = (await invoke("assignment_list")).find((x) => x.id === bib.id);
  check("The settings keep what the style check leaves out", bib2.annotated === true && JSON.stringify(bib2.checksOff) === '["layout","title"]', JSON.stringify(bib2));
  await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${bib.id}, studentId: ${id.Ada} })), 1`);
  await settle("document.querySelector('.paper [data-para]') !== null");
  await click(".reader-toolbar button", "Pages");
  await settle("document.querySelector('.pages[data-fitted] .sheet canvas')?.width > 300");
  check("A PDF shows as its own pages", await js("return document.querySelectorAll('.sheet').length === 1 && document.querySelector('.textLayer').textContent.includes('Sleep and Learning')"));
  check("Nothing shows or scrolls below the app", await js("const d=document.scrollingElement; return d.scrollHeight <= d.clientHeight && [...document.querySelectorAll('body > canvas')].every(c=>c.getClientRects().length===0)"), await js("const d=document.scrollingElement; return d.scrollHeight+' of '+d.clientHeight+', '+document.querySelectorAll('body > canvas').length+' spare canvas'"));
  await railOpen("Style check");
  await settle("document.querySelector('#evaluation-panel').innerText.includes('Read as an annotated bibliography')");
  const bibPanel = await js("return document.querySelector('#evaluation-panel').innerText");
  check("The style check says how it read the PDF and what it left out", bibPanel.includes("with 2 sources") && bibPanel.includes("Not checked for this assignment: Page layout, Title page and abstract.") && bibPanel.includes("This is a PDF"), bibPanel.slice(0, 900));
  check("It checks the sources and not the template", bibPanel.includes("DOI in the entry for Adams") && bibPanel.includes("The entry for Cole") && !bibPanel.includes("title page does not") && !bibPanel.includes("reference list labeled"), bibPanel.slice(0, 1500));
  await js("[...document.querySelectorAll('#evaluation-panel .findings button.link')].find(b=>b.textContent.includes('DOI in the entry')).click(), 1");
  await settle("getSelection().toString().length > 0");
  check("Choosing a finding selects its words on the page", await js("return getSelection().toString().includes('10.1234/abcd') && document.querySelector('.sheet').contains(getSelection().anchorNode)"));
  check("A paper with no comments says so", await js("return document.querySelector('.on-paper').textContent === 'No comments on the paper yet'"));
  await js("[...document.querySelectorAll('#evaluation-panel button')].find(b=>/^Put \\d+ comments? on the paper$/.test(b.textContent)).click(), 1");
  await settle("document.querySelector('.pages .bubble') !== null");
  const put = await invoke("mark_list", { workId: bibFile.id });
  check("Style check comments go on a PDF's words as bubbles, all at once", put.length > 0 && put.every((m) => m.note) && (await js("return document.querySelectorAll('.pages .bubble').length")) === put.length, JSON.stringify(put));
  check("The bar above the paper counts them", await js(`return document.querySelector('.on-paper').textContent.startsWith('On the paper: ${put.length} comment')`));
  await click(".on-paper button", "Next comment");
  check("Next comment moves to the first bubble", await js(`return document.activeElement.id === 'bubble-${put[0].id}'`));
  check("Each comment's highlight lies on its words and its bubble beside the page", await js("const m=document.querySelector('.m-note').getBoundingClientRect(); const s=document.querySelector('.sheet').getBoundingClientRect(); const b=document.querySelector('.pages .bubble').getBoundingClientRect(); return m.width>0 && m.left>=s.left && m.right<=s.right && b.left>=s.right && Math.abs(b.top-m.top)<60"));
  // Select words on the page with the mouse, and type over them.
  const onPageWord = await js("const d=[...document.querySelectorAll('.textLayer span')].find(x=>x.textContent.includes('helps')); d.scrollIntoView({block:'center'}); const t=d.firstChild; const i=t.data.indexOf('helps'); const r=document.createRange(); r.setStart(t,i); r.setEnd(t,i+5); const b=r.getBoundingClientRect(); return [b.left,b.right,b.top+b.height/2]");
  const mouse = (type, x) => send("Input.dispatchMouseEvent", { type, x, y: onPageWord[2], button: "left", buttons: 1, clickCount: 1 });
  await mouse("mousePressed", onPageWord[0] + 0.5); await mouse("mouseMoved", onPageWord[0] + 12); await mouse("mouseMoved", onPageWord[1] - 0.5); await mouse("mouseReleased", onPageWord[1] - 0.5);
  await wait(200);
  check("Words on the page can be selected with the mouse", (await js("return getSelection().toString()")) === "helps", await js("return getSelection().toString()"));
  await key("a");
  await settle("document.querySelector('#paper-input') !== null");
  await js("const i=document.querySelector('#paper-input'); i.value='aids'; return 1");
  await key("Enter");
  await settle("document.querySelector('.m-ins') !== null");
  const typed = (await invoke("mark_list", { workId: bibFile.id })).find((m) => m.replacement !== null);
  check("Typing over them makes an edit shown above the line", typed?.quote === "helps" && typed.replacement === "aids" && (await js("return document.querySelector('.m-ins').textContent")) === "aids", JSON.stringify(typed));
  await invoke("grade_set_additional", { assignmentId: bib.id, studentId: id.Ada, text: "Synthetic note." });
  fs.mkdirSync(exports, { recursive: true });
  const gradedPath = path.join(exports, "graded.pdf");
  // What the Save button does after the file is chosen: the marks' places on the pages go with it.
  const places = await js("const s=document.querySelector('.sheet').getBoundingClientRect(); const of=(id)=>[...document.querySelectorAll('.page-marks:not(.over) [data-marks=\"'+id+'\"]')].map(e=>e.getBoundingClientRect()).map(b=>[(b.left-s.left)/s.width,(b.top-s.top)/s.height,b.width/s.width,b.height/s.height]); return " + JSON.stringify((await invoke("mark_list", { workId: bibFile.id })).map((m) => m.id)) + ".map(id=>({markId:id,page:0,boxes:of(id)}))");
  await invoke("export_graded", { workId: bibFile.id, path: fwd(gradedPath), places });
  if (process.env.E2E_KEEP) {
    const shot = await send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(path.join(process.env.E2E_KEEP, "comments.png"), Buffer.from((shot.result ?? shot).data, "base64"));
  }
  await js("const z=document.querySelector('#reading-size'); z.selectedIndex=z.options.length-1; z.dispatchEvent(new Event('change',{bubbles:true})); return 1");
  await wait(1200);
  check("At the largest size the whole page can be reached by scrolling", await js("const v=document.querySelector('.viewer'); v.scrollLeft=0; const s=document.querySelector('.sheet').getBoundingClientRect(); const left=s.left>=v.getBoundingClientRect().left; const m=document.querySelector('.m-note').getBoundingClientRect(); return left && s.width>700 && m.left>s.left && m.right<s.right"));
  if (process.env.E2E_KEEP) {
    const large = await send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(path.join(process.env.E2E_KEEP, "large.png"), Buffer.from((large.result ?? large).data, "base64"));
  }
  await js("const z=document.querySelector('#reading-size'); z.value='1'; z.dispatchEvent(new Event('change',{bubbles:true})); return 1");
  await wait(600);
  const gradedPdf = fs.readFileSync(gradedPath).toString("latin1");
  check("One graded paper is saved as one tagged PDF", gradedPdf.includes("/StructTreeRoot") && gradedPdf.length > 10000);
  if (process.env.E2E_KEEP) fs.copyFileSync(gradedPath, path.join(process.env.E2E_KEEP, "graded.pdf"));
  check("The Save graded PDF button is on the page", await js("const b=[...document.querySelectorAll('.reader-toolbar button')].find(b=>b.textContent==='Save graded PDF'); return !!b && !b.hidden"));
  await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${bib.id}, studentId: ${id.Bo} })), 1`);
  await wait(500);
  await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${bib.id}, studentId: ${id.Ada} })), 1`);
  await settle("document.querySelector('.pages .bubble') !== null");
  check("A PDF opens on its pages with its comments, and the note above", await js("return document.querySelectorAll('.sheet').length === 1 && document.querySelector('.overall').textContent.includes('Synthetic note.')"));
  await railOpen("Citations");
  check("A source named only in an annotation is found missing", (await js("return document.querySelector('#evaluation-panel').innerText")).includes("Dunn (2017)"));
  await railOpen("Grammar check");
  await settle("/suggestion/.test(document.querySelector('#evaluation-panel h3')?.textContent ?? '')");
  check("The grammar check reads the PDF", await js("return /\\d+ suggestion/.test(document.querySelector('#evaluation-panel').innerText)"));
  check("Nothing marked hidden is showing (a PDF's text)", (await shownHidden()).length === 0, JSON.stringify(await shownHidden()));
  await click(".reader-toolbar button", "Words only");
  check("Words only shows the paper's words with the same comments", (await settle("document.querySelector('.paper [data-para]') !== null")) && (await js("return document.querySelectorAll('.paper .bubble').length")) === put.length);
  // Saving from the words still gives the paper's own pages, and goes back to the words.
  // A test cannot use the Save as window, so the page is told which file was chosen.
  const saveAs = fwd(path.join(exports, "graded from words.pdf"));
  await js(`window.realFetch = window.fetch; window.fetch = (u, o) => /dialog.*save/.test(String(u)) ? Promise.resolve(new Response(${JSON.stringify(JSON.stringify(saveAs))}, { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } })) : window.realFetch(u, o); return 1`);
  await click(".reader-toolbar button", "Save graded PDF");
  const savedWords = await settle("/^Saved the graded paper/.test(document.querySelector('[role=status]').innerText)", 15000);
  await js("window.fetch = window.realFetch; return 1");
  const sheets = (f) => (fs.readFileSync(f).toString("latin1").match(/\/MediaBox ?\[[^\]]*\]/g) ?? []).join();
  check("Saving from Words only still uses the paper's own pages, then shows the words again", savedWords && !(await statusText()).includes("without its own page layout") && sheets(saveAs) === sheets(gradedPath)
    && (await js("return document.querySelector('.paper [data-para]') !== null && document.querySelector('.pages') === null")), await statusText());
  await invoke("assignment_delete", { id: bib.id });

  // Style comments on every paper of an assignment at once, chosen by kind, and taken back.
  const cls = await invoke("assignment_create", { name: "Class style", rubricId: rubric.id });
  const planted = fs.readFileSync(path.join(repo, "crates/apa7/tests/fixtures/planted_errors.md"));
  for (const n of ["Ada", "Bo"]) { const f = path.join(inbox, `${n} class.md`); fs.writeFileSync(f, planted); await invoke("work_add", { assignmentId: cls.id, studentId: id[n], paths: [fwd(f)] }); }
  await invoke("work_add", { assignmentId: cls.id, studentId: id.Cy, paths: [fwd(path.join(inbox, "Chen_Bo_speech.wav"))] });
  const clsFiles = await invoke("work_list", { assignmentId: cls.id });
  const clsMarks = async () => { const out = {}; for (const f of clsFiles.filter((f) => f.studentId !== id.Cy)) out[f.studentId] = await invoke("mark_list", { workId: f.id }); return out; };
  await js(`import("/src/state.ts").then((m) => m.go({ view: "assignment", id: ${cls.id} })), 1`);
  await settle("document.querySelector('#class-style-h') !== null && document.querySelector('h1')?.textContent === 'Class style'");
  await click("main button", "Check every paper");
  await settle("document.querySelector('dialog h2')?.textContent === 'Choose the style comments to add'", 30000);
  if (process.env.E2E_KEEP) { const s = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(path.join(process.env.E2E_KEEP, "class-style.png"), Buffer.from((s.result ?? s).data, "base64")); }
  const offer = await js("const d=document.querySelector('dialog'); return { rows: d.querySelectorAll('tbody tr').length, two: [...d.querySelectorAll('tbody tr')].every(r=>r.cells[2].textContent==='2'), text: d.textContent }");
  check("The whole class is checked, and the comments are listed by kind", offer.rows > 5 && offer.two && /1 paper could not be checked/.test(offer.text) && /Cy Diaz: The style check reads/.test(offer.text), offer.text);
  check("Nothing goes on a paper before it is chosen", Object.values(await clsMarks()).every((m) => m.length === 0));
  await js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent==='Untick all').click(), 1");
  await js("[...document.querySelectorAll('dialog .dlg-actions button')][0].click(), 1");
  await wait(200);
  check("With nothing ticked, it asks for at least one", await js("return /Tick at least one/.test(document.querySelector('dialog .dlg-error')?.textContent ?? '')"));
  await js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent==='Tick all').click(), 1");
  const dropped = await js("const r=document.querySelector('dialog tbody tr'); r.querySelector('input').click(); return r.querySelector('.comment-words').textContent");
  const promised = Number(/Chosen: (\d+) comments? on 2 papers/.exec(await js("return document.querySelector('dialog').textContent"))?.[1]);
  await js("[...document.querySelectorAll('dialog .dlg-actions button')][0].click(), 1");
  await settle("/^Put \\d+ style comments on 2 papers/.test(document.querySelector('[role=status]').innerText)", 20000);
  const onAll = await clsMarks();
  check("The chosen comments go on every paper, and an unticked one on none", onAll[id.Ada].length + onAll[id.Bo].length === promised && onAll[id.Ada].length > 5 && Object.values(onAll).flat().every((m) => m.note && m.note !== dropped), `${promised}: ${onAll[id.Ada].length}, ${onAll[id.Bo].length}`);
  // Ready to return: the bulk comments count as unread until the paper is opened, and a classmate's name is noticed.
  const readyText = () => js("return document.querySelector('section[aria-labelledby=ready-h]')?.innerText ?? ''");
  const openCls = async () => { await js(`import("/src/state.ts").then((m) => m.go({ view: "assignment", id: ${cls.id} })), 1`); await settle("document.querySelector('#ready-h') !== null && document.querySelector('h1')?.textContent === 'Class style'"); };
  await invoke("grade_set_additional", { assignmentId: cls.id, studentId: id.Ada, text: "Bo, a good start." });
  await openCls();
  const ready1 = await readyText();
  const unread = `${onAll[id.Ada].length} style comments added with the whole class`;
  check("Ready to return lists unread style comments, unscored work and a classmate's name", ready1.includes(unread) && /Nothing is scored yet/.test(ready1) && /"Bo", a name from your roster, is in the note to the student/.test(ready1), ready1);
  await js("document.querySelector('#ready-h').scrollIntoView({ block: 'start' }), 1");
  if (process.env.E2E_KEEP) { await wait(400); const s = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(path.join(process.env.E2E_KEEP, "ready.png"), Buffer.from((s.result ?? s).data, "base64")); }
  await js("document.querySelector('section[aria-labelledby=ready-h] button[aria-label=\"Open Ada Lovelace\"]').click(), 1");
  check("Open goes to that student", await settle("document.querySelector('h1')?.textContent === 'Grading: Ada Lovelace' && document.querySelector('.paper [data-para]') !== null"));
  await wait(500);
  await invoke("grade_set_additional", { assignmentId: cls.id, studentId: id.Ada, text: "Ada, a good start." });
  await openCls();
  const ready2 = await readyText();
  check("Once the paper is opened and the note corrected, both are off the list, and the other paper's stay", !ready2.includes("from your roster") && (ready2.match(/added with the whole class/g) ?? []).length === 1, ready2);
  const clsNow = (await invoke("assignment_list")).find((x) => x.id === cls.id);
  await invoke("grade_set_additional", { assignmentId: cls.id, studentId: id.Ada, text: "Bo, a good start." });
  await invoke("assignment_update", { assignment: { ...clsNow, blind: true } });
  await openCls();
  const ready3 = await readyText();
  check("While names are hidden, the list gives none", /A classmate's name seems to be in the note/.test(ready3) && /S-\d{4}/.test(ready3) && !/\bBo\b|Ada|Lovelace|Chen/.test(ready3), ready3);
  await invoke("assignment_update", { assignment: clsNow });
  await openCls();
  // Bold and italic, typed the way they are typed anywhere else.
  await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${cls.id}, studentId: ${id.Ada} })), 1`);
  await settle("document.querySelector('h1')?.textContent === 'Grading: Ada Lovelace' && document.querySelector('.paper [data-para]') !== null");
  await railOpen("Rubric");
  await js("document.querySelector('#evaluation-panel .rich-box').focus(), 1");
  const richRow = async () => { await wait(700); return (await invoke("grade_get", { assignmentId: cls.id, studentId: id.Ada })).rows.map((r) => r.comment).find(Boolean) ?? ""; };
  const boxHas = () => js("return document.querySelector('#evaluation-panel .rich-box').value");
  await type("See  the ");
  await key("i", "ctrl");
  check("Ctrl+I presses the Italic button in", await js("return document.querySelector('#evaluation-panel .format[title^=Italic]').getAttribute('aria-pressed')") === "true");
  await type("Journal");
  await key("i", "ctrl");
  await type(", 3 < 4, ");
  await key("b", "ctrl");
  await type("now");
  await key("b", "ctrl");
  await type(".");
  const typedRich = "See  the <i>Journal</i>, 3 < 4, <b>now</b>.";
  check("Ctrl+I and Ctrl+B are kept in a rubric comment", (await richRow()) === typedRich, await richRow());
  check("They show as italic and bold, not as tags", await js("const b=document.querySelector('#evaluation-panel .rich-box'); return !b.innerText.includes('<i>') && getComputedStyle(b.querySelector('i')).fontStyle === 'italic' && +getComputedStyle(b.querySelector('b')).fontWeight >= 700"));
  check("The summary above the paper shows them too", await js("return document.querySelector('.overall dd em')?.textContent === 'Journal' && document.querySelector('.overall dd strong')?.textContent === 'now'"));
  const enter = async () => { for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, ...(type === "keyDown" ? { text: "\r" } : {}) }); await wait(120); };
  for (let k = 0; k < 2; k++) { await enter(); await type(k ? "Third" : "Second"); }
  check("Enter starts a new line", (await richRow()) === typedRich + "\nSecond\nThird", JSON.stringify(await richRow()));
  await enter();
  check("A line break at the end counts once", (await boxHas()) === typedRich + "\nSecond\nThird\n", JSON.stringify(await boxHas()));
  await type("/thesis");
  await key("Enter");
  const withCode = await richRow();
  check("A shortcut after formatted words still works, and leaves them as they were", withCode.startsWith(typedRich + "\nSecond\nThird\n") && withCode.length > typedRich.length + 25 && !withCode.includes("/thesis"), JSON.stringify(withCode));
  // Words selected, made italic with the button, and put back with Ctrl+Z.
  await js("const b=document.querySelector('#evaluation-panel .rich-box'); b.value='Read Style Guide today'; b.setSelectionRange(5, 16); document.querySelector('#evaluation-panel .format[title^=Italic]').click(); return 1");
  check("The Italic button works on selected words", (await boxHas()) === "Read <i>Style Guide</i> today", await boxHas());
  await js("document.querySelector('#evaluation-panel .format[title^=Italic]').click(), 1");
  check("Pressed again, it takes the italic off", (await boxHas()) === "Read Style Guide today", await boxHas());
  await key("b", "ctrl");
  await js("document.execCommand('undo'), 1");
  check("Undo takes back the bold", (await boxHas()) === "Read Style Guide today", await boxHas());
  // Pasted from Word: the words, with bold and italic and nothing else.
  await js(`const b=document.querySelector('#evaluation-panel .rich-box'); b.value='Add: '; b.focus(); const d=new DataTransfer(); d.setData('text/plain', 'Lark, J. (2020).  Sleep Journal, 3.\\r\\nNext'); d.setData('text/html', '<html><head><style>p{color:red}</style></head><body><p style="color:red">Lark, J.\\n (2020).&nbsp; <span style="font-style:italic">Sleep\\nJournal</span>, <b>3</b>.</p><p><img src=x onerror="window.ranPaste=1"><u>Next</u></p></body></html>'); b.dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true })); return 1`);
  const pastedRich = "Add: Lark, J. (2020).  <i>Sleep Journal</i>, <b>3</b>.\nNext";
  check("Pasting from Word keeps the words, bold and italic, and drops the rest", (await boxHas()) === pastedRich && (await js("return window.ranPaste ?? 0")) === 0 && (await js("return !document.querySelector('#evaluation-panel .rich-box').querySelector('img,u,p,span[style*=color]')")), JSON.stringify(await boxHas()));
  await key("u", "ctrl");
  check("Underline is not kept", (await boxHas()) === pastedRich, await boxHas());
  await richRow();
  if (process.env.E2E_KEEP) { const s = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(path.join(process.env.E2E_KEEP, "rich.png"), Buffer.from((s.result ?? s).data, "base64")); }
  // Beside words on the paper, and out again in the bubble.
  const marksBefore = (await clsMarks())[id.Ada].length;
  await js("const p=document.querySelector('.paper [data-para=\"1\"]') ?? document.querySelector('.paper [data-para]'); const w=document.createTreeWalker(p, NodeFilter.SHOW_TEXT); let n=w.nextNode(); while(n && n.length<6) n=w.nextNode(); const r=document.createRange(); r.setStart(n,0); r.setEnd(n,5); const s=getSelection(); s.removeAllRanges(); s.addRange(r); p.focus?.(); document.dispatchEvent(new Event('selectionchange')); return 1");
  await wait(300);
  await js("[...document.querySelectorAll('.reader-toolbar button')].find(b=>b.textContent.trim()==='Comment').click(), 1");
  await settle("document.activeElement?.id === 'paper-input'");
  if (process.env.E2E_KEEP) { const s = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(path.join(process.env.E2E_KEEP, "rich-popover.png"), Buffer.from((s.result ?? s).data, "base64")); }
  await type("Italicize ");
  await key("i", "ctrl");
  await type("this");
  await key("Enter", "ctrl");
  await wait(700);
  const richMark = (await invoke("mark_list", { workId: (await invoke("work_list", { assignmentId: cls.id })).find((w) => w.studentId === id.Ada).id })).find((m) => m.note.startsWith("Italicize"));
  check("A comment on the paper keeps its italic, and its bubble shows it", richMark?.note === "Italicize <i>this</i>" && await js("return [...document.querySelectorAll('.bubble .note em')].some(e=>e.textContent==='this')"), JSON.stringify(richMark?.note));
  if (richMark) await invoke("mark_delete", { id: richMark.id });
  check("The paper's other comments are as they were", (await clsMarks())[id.Ada].length === marksBefore);
  for (const r of (await invoke("grade_get", { assignmentId: cls.id, studentId: id.Ada })).rows.filter((x) => x.comment)) await invoke("grade_set_comment", { assignmentId: cls.id, studentId: id.Ada, criterionId: r.criterionId, subrowId: r.subrowId, text: "" });
  await openCls();
  // One is changed by hand, and stays when the rest are taken back.
  await invoke("mark_save", { mark: { ...onAll[id.Ada][0], note: "My own words." } });
  await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.startsWith('Take back the') && !b.hidden)");
  await js(`window.realFetch = window.fetch; window.fetch = (u, o) => /dialog/.test(String(u)) ? Promise.resolve(new Response(/message/.test(String(u)) ? '"Take back"' : "true", { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } })) : window.realFetch(u, o); return 1`);
  await click("main button", "Take back the");
  const took = await settle("/^Took back \\d+/.test(document.querySelector('[role=status]').innerText)", 10000);
  await js("window.fetch = window.realFetch; return 1");
  const leftOn = Object.values(await clsMarks()).flat();
  check("The batch can be taken back, and a comment changed since stays", took && leftOn.length === 1 && leftOn[0].note === "My own words.", `${await statusText()} / ${leftOn.length}`);

  // A check whose answer comes after its page was left says nothing on the page shown now, whether it worked or failed.
  const expanded = "document.querySelector('.evaluation-rail button[aria-expanded=true]')?.textContent ?? ''";
  let toolBefore = null;
  const openClsPaper = async () => { await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${cls.id}, studentId: ${id.Ada} })), 1`); await settle("document.querySelector('h1')?.textContent === 'Grading: Ada Lovelace' && document.querySelector('.paper [data-para]') !== null"); };
  for (const [command, tool] of [["grammar_check", "Grammar check"], ["apa_review", "Style check"], ["patterns_check", "Writing patterns"]]) {
    for (const fails of [false, true]) {
      // The real reply (or a made-up failure) is kept back until heldGo is called.
      await js(`window.realFetch = window.fetch; window.held = []; window.heldOpen = new Promise((r) => { window.heldGo = r; });
        window.fetch = (u, o) => { if (!String(u).includes(${JSON.stringify(command)})) return window.realFetch(u, o);
          const reply = (async () => { const r = ${fails} ? new Response('"A made-up failure."', { headers: { "Content-Type": "application/json", "Tauri-Response": "error" } }) : await window.realFetch(u, o); await window.heldOpen; return r; })();
          window.held.push(reply); return reply; }; return 1`);
      await openClsPaper();
      toolBefore ??= await js(expanded);
      if (!(await js(expanded)).includes(tool)) await railOpen(tool);
      const asked = await settle("window.held.length > 0", 20000);
      await openCls();
      await js(`import("/src/ui.ts").then((m) => m.status("A newer message.")), 1`);
      const newer = await settle("document.querySelector('[role=status]').innerText === 'A newer message.'");
      await js("window.heldGo(); await Promise.all(window.held); return 1");
      await wait(600);
      check(`${tool}: ${fails ? "a failure" : "a result"} that comes after the page was left does not replace a newer message`, asked && newer && (await statusText()) === "A newer message.", `${asked} / ${newer} / ${await statusText()}`);
      await js("window.fetch = window.realFetch; return 1");
    }
  }
  // The panel open before is left open again for the steps below.
  await openClsPaper();
  if ((await js(expanded)) !== toolBefore) await click(".evaluation-rail button", toolBefore || (await js(expanded)));
  await openCls();
  await invoke("assignment_delete", { id: cls.id });

  // Papers from students who are not on the roster.
  const late = await invoke("assignment_create", { name: "Late papers", rubricId: rubric.id });
  for (const f of ["Hopper_Grace.txt", "outline two.txt", "outline three.txt"]) fs.writeFileSync(path.join(inbox, f), "A made-up paper.\n");
  await js(`Promise.all([import("/src/views/papers.ts"), import("/src/api.ts")]).then(async ([p, m]) => p.addMatchedPapers((await m.api.assignmentList()).find((x) => x.id === ${late.id}), await m.api.overview(${late.id}), ${JSON.stringify(["Hopper_Grace.txt", "outline two.txt", "outline three.txt"].map((f) => fwd(path.join(inbox, f))))})), 1`);
  await settle("document.querySelectorAll('dialog select').length === 3");
  const pickNew = (i) => js(`const s=document.querySelectorAll('dialog select')[${i}]; s.value='new'; s.dispatchEvent(new Event('change')); return 1`);
  const nameAt = (i, t) => js(`document.querySelectorAll('dialog .new-student input')[${i}].value=${JSON.stringify(t)}; return 1`);
  const addThem = () => js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent==='Add the chosen papers').click(), 1");
  check("The name box shows only for a new student", await js("return [...document.querySelectorAll('dialog .new-student')].every(x=>x.hidden) && document.querySelector('#new-student-hint').hidden"));
  await pickNew(0);
  await pickNew(1);
  check("A new student's name comes from the file", await js("return document.querySelectorAll('dialog .new-student input')[0].value === 'Hopper Grace' && !document.querySelectorAll('dialog .new-student')[0].hidden && document.querySelectorAll('dialog .new-student')[2].hidden && !document.querySelector('#new-student-hint').hidden"));
  await nameAt(1, "ada lovelace");
  await addThem();
  await settle("!document.querySelector('dialog .dlg-error').hidden");
  const rosterSize = (await invoke("student_list")).length;
  check("A name already on the roster is questioned, and nothing is added", (await js("return document.querySelector('dialog .dlg-error').textContent")).includes("already on the roster") && rosterSize === Object.keys(id).length && (await invoke("work_list", { assignmentId: late.id })).length === 0, String(rosterSize));
  await nameAt(0, "Hopper, Grace");
  await nameAt(1, "Grace Hopper");
  await addThem();
  await settle("document.querySelector('dialog') === null");
  const grace = (await invoke("student_list")).filter((s) => s.name === "Grace Hopper");
  const latePapers = await invoke("work_list", { assignmentId: late.id });
  check("Two papers with one new name make one student, sorted by last name", grace.length === 1 && grace[0].sortName === "Hopper, Grace" && latePapers.length === 2 && latePapers.every((w) => w.studentId === grace[0].id), JSON.stringify([grace, latePapers.length]));
  check("The message says a student was added", /2 paper\(s\).*1 new student added to the roster/.test(await statusText()), await statusText());
  await invoke("assignment_delete", { id: late.id });
  await invoke("student_delete", { id: grace[0].id });

  // Hide names: codes for names, and names covered on the paper where they are found.
  const long = ["This paper looks at how sleep helps students learn, and at what", "Lovelace (1843) wrote about habits of study long before schools", "kept records. Ada Lovelace thanks her friend Addie Byron for the", "many talks that shaped these pages and for reading every draft."];
  fs.writeFileSync(path.join(inbox, "names.pdf"), courierPdf([[200, "Sleep and Learning"], [220, "Ada B. Lovelace"], [200, "Sample College"], ...long.map((t, i) => [72, t, 560 - i * 14]), [450, "LOVELACE 1", 760]]));
  const hid = await invoke("assignment_create", { name: "Names", rubricId: rubric.id });
  const [hidFile] = await invoke("work_add", { assignmentId: hid.id, studentId: id.Ada, paths: [fwd(path.join(inbox, "names.pdf"))] });
  await invoke("grade_set_additional", { assignmentId: hid.id, studentId: id.Ada, text: "Ada, a good start." });
  await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${hid.id}, studentId: ${id.Ada} })), 1`);
  await settle("document.querySelector('h1')?.textContent === 'Grading: Ada Lovelace' && document.querySelector('.paper [data-para]') !== null");
  await click(".reader-toolbar button", "Pages");
  await settle("document.querySelector('.pages[data-fitted] .sheet canvas')?.width > 300");
  check("Names show until they are hidden", await js("return document.querySelectorAll('.name-cover').length === 0 && document.querySelector('.name-tools').hidden && document.querySelector('.name-toggle').textContent === 'Hide names'"));
  const before = fs.readFileSync(hidFile.path);
  await click(".name-toggle", "Hide names");
  await settle("document.querySelector('.name-toggle')?.textContent === 'Show names' && document.querySelectorAll('.name-cover').length > 0");
  /** For each phrase, whether every place it stands on the pages is wholly under a cover. */
  const under = (...phrases) => js(`const covers=[...document.querySelectorAll('.name-cover')].map(c=>c.getBoundingClientRect()); const out={}; for (const p of ${JSON.stringify(phrases)}) { const hits=[]; for (const d of document.querySelectorAll('.textLayer > span:not(.name-stand-in)')) { const n=d.firstChild; if(!n) continue; for (let i=n.data.indexOf(p);i>=0;i=n.data.indexOf(p,i+1)) { const r=document.createRange(); r.setStart(n,i); r.setEnd(n,i+p.length); const b=r.getBoundingClientRect(); hits.push(covers.some(c=>c.left<=b.left+0.5&&c.right>=b.right-0.5&&c.top<=b.top+0.5&&c.bottom>=b.bottom-0.5)); } } out[p]=hits.join(); } return out`);
  const u = await under("LOVELACE", "Ada B. Lovelace", "Ada Lovelace", "Lovelace (1843)", "Addie Byron", "Sleep and Learning");
  check("The header, author line and full name are covered; a cited author and the title are not", u.LOVELACE === "true" && u["Ada B. Lovelace"] === "true" && u["Ada Lovelace"] === "true" && u["Lovelace (1843)"] === "false" && u["Sleep and Learning"] === "false", JSON.stringify(u));
  const shot = async (name) => { if (!process.env.E2E_KEEP) return; await wait(500); const s = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(path.join(process.env.E2E_KEEP, name), Buffer.from((s.result ?? s).data, "base64")); };
  await shot("names-pages.png");
  // The boxes comments are typed in hold what the instructor wrote, so they are left out here, as plain text boxes were.
  check("The student's name is nowhere else on the screen", await js("const c=document.body.cloneNode(true); c.querySelectorAll('.textLayer > span:not(.name-stand-in), script, style, .rich-box').forEach(x=>x.remove()); return !/Ada(?!pt|die)/.test(c.textContent) && /^Grading: S-/.test(document.querySelector('h1').textContent)"), await js("const c=document.body.cloneNode(true); c.querySelectorAll('.textLayer > span:not(.name-stand-in), script, style, .rich-box').forEach(x=>x.remove()); const i=c.textContent.search(/Ada(?!pt|die)/); return document.querySelector('h1').textContent+' / '+c.textContent.slice(Math.max(0,i-60),i+60)"));
  await railOpen("Note to student");
  const coveredIn = (sel) => js(`const b=document.querySelector(${JSON.stringify(sel)}); return [...(CSS.highlights.get('hidden-name')??[])].filter(r=>b.contains(r.startContainer)).map(r=>r.toString())`);
  check("A name in the note's box is covered and the rest is not", JSON.stringify(await coveredIn("#additional")) === '["Ada"]' && (await js("return document.querySelector('#additional').value")) === "Ada, a good start.", JSON.stringify(await coveredIn("#additional")));
  await js("const b=document.querySelector('#additional'); b.scrollIntoView({block:'center'}); b.focus(); b.setSelectionRange(0, b.words.length); return 1");
  await shot("names-box-selected.png");
  await js("const b=document.querySelector('#additional'); b.setSelectionRange(b.words.length, b.words.length); return 1");
  await type(" Well done, Ada Lovelace.");
  check("A name is covered as it is typed, and stays in the note", JSON.stringify(await coveredIn("#additional")) === '["Ada","Ada","Lovelace"]' && (await js("return document.querySelector('#additional').value")) === "Ada, a good start. Well done, Ada Lovelace.", JSON.stringify(await coveredIn("#additional")));
  await wait(900);
  await shot("names-box.png");
  check("The note is saved with its names", (await invoke("grade_get", { assignmentId: hid.id, studentId: id.Ada })).additional === "Ada, a good start. Well done, Ada Lovelace.");
  await js("const b=document.querySelector('#additional'); b.focus(); b.setSelectionRange(0, 0); return 1");
  check("A screen reader is told a name is hidden, not the name", await js("return [...document.querySelectorAll('.textLayer > span:not(.name-stand-in)')].filter(d=>/Ada (B. )?Lovelace|LOVELACE/.test(d.textContent)).every(d=>d.getAttribute('aria-hidden')==='true' && d.nextElementSibling.textContent.includes('[name hidden]') && !/Ada/.test(d.nextElementSibling.textContent))"));
  check("The bar says how many, and that pictures are not checked", await js("return /^Names hidden where found \\(\\d+ places?\\)\\. Pictures are not checked\\.$/.test(document.querySelector('.name-tools [aria-live]').textContent)"), await js("return document.querySelector('.name-tools').textContent"));
  // A nickname is missed: select it and choose Hide this.
  await js("const d=[...document.querySelectorAll('.textLayer > span:not(.name-stand-in)')].find(x=>x.textContent.includes('Addie')); const n=d.firstChild; const i=n.data.indexOf('Addie'); const r=document.createRange(); r.setStart(n,i); r.setEnd(n,i+11); const s=getSelection(); s.removeAllRanges(); s.addRange(r); return 1");
  await wait(200);
  await click(".name-tools button", "Hide this");
  await settle("[...document.querySelectorAll('.name-tools button')].some(b=>b.textContent==='Undo Hide this' && !b.hidden)");
  check("Hide this covers the words selected", (await under("Addie Byron"))["Addie Byron"] === "true" && JSON.stringify(await invoke("hidden_words", { workId: hidFile.id })) === '["Addie Byron"]');
  await click(".reader-toolbar button", "Words only");
  await settle("document.querySelector('.paper [data-para]') !== null");
  const asWords = await js("return document.querySelector('.paper').textContent");
  check("Words only covers the same names and keeps the cited author", !/Ada|Addie/.test(asWords) && asWords.includes("Lovelace (1843)") && asWords.includes("[name hidden]"), asWords);
  await shot("names-words.png");
  // Hiding by keyboard, with nothing selected.
  await js("getSelection().removeAllRanges(); return 1");
  await click(".name-tools button", "Hide this");
  await settle("document.querySelector('dialog input') !== null");
  await type("Sample College");
  await js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent==='Hide').click(), 1");
  await settle("!document.querySelector('.paper').textContent.includes('Sample College')");
  check("Words to hide can be typed instead of selected", !(await js("return document.querySelector('.paper').textContent")).includes("Sample College") && (await js("return document.querySelector('dialog') === null")));
  await click(".name-tools button", "Undo Hide this");
  check("Undo Hide this shows the last ones again", (await settle("document.querySelector('.paper').textContent.includes('Sample College')")) && !(await js("return document.querySelector('.paper').textContent")).includes("Addie"));
  // An edit typed on the paper.
  await js("const p=[...document.querySelectorAll('.paper [data-para]')].find(x=>x.textContent.includes('This paper looks')); const w=document.createTreeWalker(p, NodeFilter.SHOW_TEXT); let n; while ((n=w.nextNode()) && !n.data.includes('This paper')); const i=n.data.indexOf('paper'); const r=document.createRange(); r.setStart(n,i); r.setEnd(n,i+5); const s=getSelection(); s.removeAllRanges(); s.addRange(r); return 1");
  await wait(200);
  await click(".reader-toolbar button", "Edit");
  await settle("document.activeElement?.id === 'paper-input'");
  await js("document.activeElement.setSelectionRange(0, document.activeElement.words.length); return 1");
  await type("essay by Ada Lovelace");
  check("A name typed in an edit is covered too", JSON.stringify(await coveredIn("#paper-input")) === '["Ada","Lovelace"]' && (await js("return document.querySelector('#paper-input').value")) === "essay by Ada Lovelace", JSON.stringify(await coveredIn("#paper-input")));
  await shot("names-edit.png");
  await key("b", "ctrl");
  await key("Enter");
  await settle("document.querySelector('#paper-input') === null");
  const typedEdit = await invoke("mark_list", { workId: hidFile.id });
  check("The edit is saved as typed, in plain words", typedEdit.length === 1 && typedEdit[0].replacement === "essay by Ada Lovelace" && typedEdit[0].quote === "paper", JSON.stringify(typedEdit));
  await invoke("mark_delete", { id: typedEdit[0].id });
  // Leaving and coming back keeps what was hidden.
  await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${hid.id}, studentId: ${id.Bo} })), 1`);
  await wait(500);
  await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${hid.id}, studentId: ${id.Ada} })), 1`);
  await settle("document.querySelector('.paper [data-para]') !== null && !/Ada/.test(document.querySelector('.paper').textContent)");
  check("What was hidden stays hidden on coming back", !/Ada|Addie/.test(await js("return document.querySelector('.paper').textContent")));
  await click(".name-toggle", "Show names");
  await settle("document.querySelector('dialog') !== null");
  await key("Escape");
  check("Showing names asks first, and Escape keeps them hidden", await js("return document.querySelector('dialog') === null && document.querySelector('.name-toggle').textContent === 'Show names'"));
  await click(".name-toggle", "Show names");
  await settle("document.querySelector('dialog') !== null");
  await js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent==='Show names').click(), 1");
  check("Show names brings them back", (await settle("document.querySelector('h1')?.textContent === 'Grading: Ada Lovelace' && /Ada Lovelace/.test(document.querySelector('.paper')?.textContent ?? '')")) && (await js("return /Addie Byron/.test(document.querySelector('.paper').textContent)")));
  check("The student's file is unchanged", before.equals(fs.readFileSync(hidFile.path)));

  // Copies without names: a PDF whose names are gone, from its own pages, and one made through Word or from the words alone.
  const bare = path.join(exports, "without names");
  fs.mkdirSync(bare, { recursive: true });
  const styled = (t, centre) => `<w:p><w:pPr>${centre ? '<w:jc w:val="center"/>' : ""}</w:pPr><w:r><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/><w:sz w:val="24"/></w:rPr><w:t xml:space="preserve">${t}</w:t></w:r></w:p>`;
  const nameWork = [["Sleep and Study Habits", true], ["Dee Evans", true], ["Sample College", true], ["Iiiiiiii llllllll tttttt WWWWWWW MMMMMMM the many friends of Dee Evans thanked Bo Chen warmly for reading every one of these pages, as Evans (2010) would have wished them to, and the work went on well after that.", false]];
  fs.writeFileSync(path.join(inbox, "dee names.docx"), zip([["[Content_Types].xml", '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'], ["_rels/.rels", '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>'], ["word/document.xml", `<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${nameWork.map(([t, c]) => styled(t, c)).join("")}</w:body></w:document>`]]));
  fs.writeFileSync(path.join(inbox, "cy names.txt"), "Sleep\nCy Diaz\n\nThis is a paper in plain words by Cy Diaz.\n");
  fs.writeFileSync(path.join(inbox, "bo scan.pdf"), courierPdf([]));
  await invoke("work_add", { assignmentId: hid.id, studentId: id.Dee, paths: [fwd(path.join(inbox, "dee names.docx"))] });
  await invoke("work_add", { assignmentId: hid.id, studentId: id.Cy, paths: [fwd(path.join(inbox, "cy names.txt"))] });
  await invoke("work_add", { assignmentId: hid.id, studentId: id.Bo, paths: [fwd(path.join(inbox, "bo scan.pdf"))] });
  await js(`import("/src/state.ts").then((m) => m.go({ view: "assignment", id: ${hid.id} })), 1`);
  await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.includes('Save copies without names') && !b.disabled)");
  await js(`window.realFetch = window.fetch; window.fetch = (u, o) => /dialog.*open/.test(String(u)) ? Promise.resolve(new Response(${JSON.stringify(JSON.stringify(fwd(bare)))}, { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } })) : window.realFetch(u, o); return 1`);
  await js("[...document.querySelectorAll('main button')].find(b=>b.textContent.includes('Save copies without names')).click(), 1");
  await settle("document.querySelector('dialog') !== null");
  check("Saving copies without names says first what can be missed", await js("return /Look over every copy before you share it/.test(document.querySelector('dialog').innerText)"));
  await js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent.startsWith('Choose a folder')).click(), 1");
  await settle("document.querySelector('dialog h2')?.textContent === 'Look these over before you share them'", 120000);
  await js("window.fetch = window.realFetch; return 1");
  const told = await js("return document.querySelector('dialog').innerText");
  await shot("without-names-report.png");
  const bareFiles = fs.readdirSync(bare);
  check("A copy is written for each paper with words, named by code alone", bareFiles.length === 3 && bareFiles.every((f) => /^S-\d{4} - Names\.pdf$/.test(f)), bareFiles.join());
  check("A paper with no words to read is left out, and says why", /Bo Chen: This paper is a scan/.test(told), told);
  check("The list says what to look at", /left in \d+ places?, where it may be an author/.test(told) && /words only/.test(told), told);
  check("Nothing is left of the pages laid out unseen", await js("return document.querySelector('.offstage') === null"));
  const codeOf = Object.fromEntries([...told.matchAll(/(S-\d{4}) \((\w+) /g)].map((m) => [m[2], m[1]]));
  /** Opens a copy the way a reader would: its words, its details, and how dark given boxes of its first page are (in points, from the top left). */
  const readCopy = (who, boxes) => js(`const pdfjs = await import("/node_modules/pdfjs-dist/legacy/build/pdf.mjs"); pdfjs.GlobalWorkerOptions.workerSrc ||= "/node_modules/pdfjs-dist/legacy/build/pdf.worker.min.mjs"; const task = pdfjs.getDocument({ data: Uint8Array.from(atob(${JSON.stringify(fs.readFileSync(path.join(bare, `${codeOf[who]} - Names.pdf`)).toString("base64"))}), c => c.charCodeAt(0)), useWasm: false }); const doc = await task.promise; const page = await doc.getPage(1); const text = (await page.getTextContent()).items.map(i => i.str).join(""); const meta = JSON.stringify(await doc.getMetadata()); const v = page.getViewport({ scale: 2 }); const c = document.createElement("canvas"); c.width = v.width; c.height = v.height; await page.render({ canvas: c, viewport: v }).promise; const x = c.getContext("2d"); const light = ${JSON.stringify(boxes)}.map(([l, t, w, h]) => { const d = x.getImageData(l * 2, t * 2, w * 2, h * 2).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > 60) n++; return Math.round(n / (d.length / 4) * 100); }); const png = c.toDataURL("image/png").split(",")[1]; await task.destroy(); return { text, meta, light, png }`);
  // Courier is 7.2 points a letter at this size, so the place of every word is known.
  const at = (x, y, skip, n) => [x + skip * 7.2, 792 - y - 9, n * 7.2, 11];
  const one = await readCopy("Ada", [at(220, 672, 0, 15), at(450, 760, 0, 8), at(72, 532, 14, 12), at(72, 532, 27, 6), at(72, 546, 0, 8), at(72, 532, 45, 11)]);
  check("On the picture, the author line, page header, full name and hidden words are solid black", [0, 1, 2, 5].every((i) => one.light[i] === 0), JSON.stringify(one.light));
  check("The words beside a name, and a cited author, can still be read", one.light[3] > 50 && one.light[4] > 50, JSON.stringify(one.light));
  check("The words in the copy have no name in them, and say where one was", !/Ada|Byron|LOVELACE/.test(one.text) && one.text.includes("[name removed]") && one.text.includes("Lovelace (1843)") && one.text.includes("thanks her friend"), one.text);
  const raw = fs.readFileSync(path.join(bare, `${codeOf.Ada} - Names.pdf`)).toString("latin1");
  check("The copy is tagged, and its details name only the code", raw.includes("/StructTreeRoot") && raw.includes("/Marked true") && one.meta.includes(codeOf.Ada) && !/Ada |Lovelace/.test(one.meta) && !/Ada |Byron/.test(raw), one.meta);
  const dee = await readCopy("Dee", []);
  check("A Word paper's copy has no student's name in its words", !/Dee|Bo Chen/.test(dee.text) && dee.text.includes("Evans (2010)") && dee.text.includes("[name removed]"), dee.text);
  const cy = await readCopy("Cy", []);
  check("A plain text paper's copy is made from its words, without the name", !/Cy|Diaz/.test(cy.text) && cy.text.includes("This is a paper in plain words by [name removed]."), cy.text);
  if (process.env.E2E_KEEP) for (const [n, x] of Object.entries({ ada: one, dee, cy })) fs.writeFileSync(path.join(process.env.E2E_KEEP, `without-${n}.png`), Buffer.from(x.png, "base64"));
  check("The student's file is still unchanged", before.equals(fs.readFileSync(hidFile.path)));
  await js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent==='OK').click(), 1");
  await js(`import("/src/state.ts").then((m) => m.go({ view: "grade", assignmentId: ${hid.id}, studentId: ${id.Ada} })), 1`);
  check("One paper's copy can be saved from the grading page", await settle("[...document.querySelectorAll('.reader-toolbar button')].some(b=>b.textContent.includes('Save copy without names') && !b.hidden)"));

  // Graded PDFs for the class, while names are still hidden on screen.
  const back = path.join(exports, "graded class");
  fs.mkdirSync(back, { recursive: true });
  const hidNow = (await invoke("assignment_list")).find((x) => x.id === hid.id);
  await invoke("assignment_update", { assignment: { ...hidNow, blind: true } });
  await js(`import("/src/state.ts").then((m) => m.go({ view: "assignment", id: ${hid.id} })), 1`);
  await settle("[...document.querySelectorAll('main button')].some(b=>b.textContent.includes('Save graded PDFs') && !b.disabled)");
  await js(`window.realFetch = window.fetch; window.fetch = (u, o) => /dialog.*open/.test(String(u)) ? Promise.resolve(new Response(${JSON.stringify(JSON.stringify(fwd(back)))}, { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } })) : window.realFetch(u, o); return 1`);
  await js("[...document.querySelectorAll('main button')].find(b=>b.textContent.includes('Save graded PDFs')).click(), 1");
  await settle("document.querySelector('dialog') !== null");
  await shot("graded-class.png");
  check("Graded PDFs for the class: papers not fully scored are left out unless included, and real names are mentioned", await js("const d=document.querySelector('dialog'); return /No paper is fully scored yet/.test(d.innerText) && /not fully scored/.test(d.innerText) && /real name/.test(d.innerText) && d.querySelector('input[type=checkbox]').checked === false"), await js("return document.querySelector('dialog').innerText"));
  await js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent.startsWith('Choose a folder')).click(), 1");
  await wait(300);
  check("With nothing to save it says so and stays open", fs.readdirSync(back).length === 0 && (await js("return document.querySelector('dialog input[type=checkbox]') !== null")));
  await js("document.querySelector('dialog input[type=checkbox]').click(); [...document.querySelectorAll('dialog button')].find(b=>b.textContent.startsWith('Choose a folder')).click(); return 1");
  await settle("/saved$/.test(document.querySelector('dialog h2')?.textContent ?? '')", 120000);
  await js("window.fetch = window.realFetch; return 1");
  const gradedSaid = await js("return document.querySelector('dialog').innerText");
  await shot("graded-class-report.png");
  const gradedFiles = fs.readdirSync(back).sort();
  check("Every kind of paper gives one graded PDF, a scan too, named for its student", gradedFiles.join() === ["Ada Lovelace", "Bo Chen", "Cy Diaz", "Dee Evans"].map((n) => `${n} - Names (graded).pdf`).join(), `${gradedFiles.join()} ${gradedSaid}`);
  check("Each is a tagged PDF", gradedFiles.every((f) => fs.readFileSync(path.join(back, f)).toString("latin1").includes("/StructTreeRoot")));
  check("The list on screen names students by code while names are hidden", /S-\d{4}/.test(gradedSaid) && !/Lovelace|Chen|Diaz|Evans/.test(gradedSaid), gradedSaid);
  check("Nothing is left of the pages laid out unseen, after the class too", await js("return document.querySelector('.offstage') === null"));
  await js("[...document.querySelectorAll('dialog button')].find(b=>b.textContent==='OK').click(), 1");
  await invoke("assignment_delete", { id: hid.id });

  // Exports.
  for (const d of ["forms", "combined", "word"]) fs.mkdirSync(path.join(exports, d), { recursive: true });
  const forms = await invoke("export_forms", { assignmentId: a.id, folder: fwd(path.join(exports, "forms")), combined: false, studentIds: null });
  const tagged = (f) => { const b = fs.readFileSync(f).toString("latin1"); return b.includes("/StructTreeRoot") && b.includes("/Marked true") && b.includes("/Lang"); };
  check("A tagged PDF form is written for each scored student", forms.files.length === 2 && forms.files.every(tagged), JSON.stringify(forms.files));
  const combined = await invoke("export_forms", { assignmentId: a.id, folder: fwd(path.join(exports, "combined")), combined: true, studentIds: null });
  check("One combined, tagged PDF for the class", combined.files.length === 1 && tagged(combined.files[0]));
  const word = await invoke("export_annotated", { assignmentId: a.id, folder: fwd(path.join(exports, "word")), author: "E2E Grader", includeApa: true, studentIds: null });
  const docx = word.files[0] ? fs.readFileSync(word.files[0]).toString("latin1") : "";
  check("The annotated Word copy has comments and tracked changes", word.files.length === 1 && docx.includes("word/comments.xml") && word.changes > 0 && word.comments > 0, JSON.stringify(word));
  const profiles = await invoke("profile_list");
  for (const p of profiles) await invoke("export_grades", { assignmentId: a.id, profileId: p.id, column: "Paper 1", path: fwd(path.join(exports, `grades-${p.id}.csv`)) });
  const canvas = fs.readFileSync(path.join(exports, "grades-canvas.csv"), "utf8");
  check("Grade files are written for every LMS profile, with the right totals", profiles.length >= 4 && profiles.every((p) => fs.existsSync(path.join(exports, `grades-${p.id}.csv`))) && /Ada Lovelace,.*,13\.5\r?\n/.test(canvas) && /Dee Evans,.*,19\r?\n/.test(canvas), canvas);
  await invoke("export_summary", { assignmentId: a.id, path: fwd(path.join(exports, "summary.pdf")) });
  await invoke("export_summary", { assignmentId: a.id, path: fwd(path.join(exports, "summary.csv")) });
  check("The class summary is written as tagged PDF and CSV", tagged(path.join(exports, "summary.pdf")) && fs.readFileSync(path.join(exports, "summary.csv"), "utf8").includes("Total (20)"));

  // Force-quit half a second after typing.
  await openGrading("Bo Chen");
  await key("ArrowDown", "alt");
  await key("3");
  await js("document.querySelector('#evaluation-panel .rich-box').focus(), 1");
  await type("Typed just before a crash.");
  await wait(500);
  const rowBefore = await js("document.activeElement.getAttribute('aria-label')");
  await killApp();
  await startApp();
  await invoke("course_open", { dir: fwd(course), passphrase: null });
  const bo = await invoke("grade_get", { assignmentId: a.id, studentId: id.Bo });
  const typedRow = bo.rows.find((r) => r.comment === "Typed just before a crash.");
  check("Force-quitting half a second after typing loses no score or comment", !!typedRow && bo.rows.some((r) => r.score === 3000), `${rowBefore}: ${JSON.stringify(bo.rows)}`);

  // Locked course: sealed on disk, media still plays.
  // One paper is open in another program meanwhile, so its readable copy cannot be removed until that program lets go.
  const firstFile = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); const f = e.isDirectory() ? firstFile(p) : p; if (f) return f; } return null; };
  const heldFile = firstFile(path.join(course, "originals"));
  const holder = spawn("powershell", ["-NoProfile", "-Command", "$f = [IO.File]::Open($env:OSG_HELD, 'Open', 'Read', 'Read'); [Console]::Out.WriteLine('held'); [void][Console]::In.ReadLine(); $f.Close()"], { env: { ...process.env, OSG_HELD: heldFile } });
  await new Promise((r) => holder.stdout.once("data", r));
  await invoke("course_lock", { passphrase: "synthetic test phrase 42" });
  await js("location.reload(), 1");
  await settle("document.querySelector('.course-name')?.textContent === 'E2E Course'");
  await click("header button", "Settings and privacy");
  check("A readable paper that a lock could not remove is named in Settings", await settle(`document.querySelector('[aria-labelledby=lock-h] .notice')?.textContent.includes(${JSON.stringify(path.basename(heldFile))})`));
  await shot("left-behind.png");
  holder.stdin.end("\n");
  await new Promise((r) => holder.once("exit", r));
  const reopened = await invoke("course_open", { dir: fwd(course), passphrase: "synthetic test phrase 42" });
  check("It is removed when the course is next opened", reopened.leftBehind.length === 0 && !fs.existsSync(heldFile), JSON.stringify(reopened));
  await js("location.reload(), 1");
  await settle("document.querySelector('.course-name')?.textContent === 'E2E Course'");
  await openGrading("Bo Chen");
  await settle("document.querySelector('audio')?.readyState >= 1");
  // Unsealing into memory takes a moment on a cold start, so allow a few seconds of play.
  const sealedAudio = await js("const p=document.querySelector('audio'); p.muted=true; await p.play().catch(()=>{}); for (let i=0;i<20&&p.currentTime<0.5;i++) await new Promise(r=>setTimeout(r,250)); p.pause(); return [p.currentSrc.startsWith('http://osgmedia.localhost/'), p.currentTime, p.error?.code ?? null]");
  check("In a locked course, audio plays from memory through the app's own address", sealedAudio[0] && sealedAudio[1] >= 0.5 && sealedAudio[2] === null, JSON.stringify(sealedAudio));
  const originals = [];
  const walk = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) walk(p); else originals.push(p); } };
  walk(path.join(course, "originals"));
  check("In a locked course, every student file on disk is sealed", originals.length === 3 && originals.every((f) => fs.readFileSync(f).subarray(0, 7).toString() === "OSGENC1"));
  const needles = ["Lovelace", "Bo Chen", "Diaz", "Evans", "alovelace", "Typed just before"];
  const leftovers = () => { const out = []; const w = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) w(p); else { const t = fs.readFileSync(p).toString("latin1"); for (const n of needles) if (t.includes(n) || e.name.includes(n)) out.push(`${e.name}: ${n}`); } } }; w(course); return out; };
  check("In a locked course, no student name or comment is on disk in plain text", leftovers().length === 0, leftovers().join(", "));

  // Back up the course: the first by command, as the folder picker is the system's own; then from the page, which remembers the folder.
  const usb = path.join(path.dirname(course), "e2e-backups");
  fs.mkdirSync(usb, { recursive: true });
  await invoke("course_backup", { folder: usb, stamp: "2026-12-16 1015" });
  await key("1", "alt");
  await settle("document.querySelector('h1')?.textContent === 'Assignments'");
  check("The Assignments page says when the course was last backed up", await settle("document.querySelector('main').textContent.includes('Last backed up December 16, 2026 at 10:15')"));
  await click("main button", "Back up this course…");
  await settle("document.querySelector('dialog')");
  check("The backup dialog has the last folder filled in", (await js("return document.querySelector('dialog input').value")) === usb);
  await shot("backup.png");
  await click("dialog button", "Back up");
  check("Back up says where the copy went", await settle("!document.querySelector('dialog') && document.getElementById('status-msg').textContent.startsWith('Backed up, with 3 student files, to ')", 15000), await js("return document.getElementById('status-msg').textContent"));
  const backups = fs.readdirSync(usb);
  check("Each backup is a whole course in its own dated folder", backups.length === 2 && backups.every((b) => /^E2E Course backup \d{4}-\d\d-\d\d \d{4}$/.test(b) && fs.existsSync(path.join(usb, b, "course.osgrade"))), backups.join(", "));
  const plainBackup = (d) => fs.readdirSync(d, { withFileTypes: true }).some((e) => e.isDirectory() ? plainBackup(path.join(d, e.name)) : needles.some((n) => fs.readFileSync(path.join(d, e.name)).toString("latin1").includes(n)));
  check("A locked course's backup holds no student name in plain text", !plainBackup(usb));

  // Purge.
  await invoke("course_purge", { confirmName: "E2E Course" });
  await wait(500);
  check("A purged course leaves no student names or files on disk", leftovers().length === 0 && (!fs.existsSync(path.join(course, "originals")) || fs.readdirSync(path.join(course, "originals"), { recursive: true }).every((f) => fs.statSync(path.join(course, "originals", f)).isDirectory())), leftovers().join(", "));

  // Settings and privacy always has a way back, with a course open and without one.
  await key("4", "alt");
  await settle("document.querySelector('h1')?.textContent === 'Comment library'");
  await click("header button", "Settings and privacy");
  await settle("document.querySelector('h1')?.textContent === 'Settings and privacy'");
  await click("main button", "Done, back to the course");
  check("Done in Settings returns to the view it was opened from", await settle("document.querySelector('h1')?.textContent === 'Comment library'"), JSON.stringify(await heading()));
  await click("header button", "Close course");
  await settle("[...document.querySelectorAll('header button')].some(b=>b.textContent==='Start page')");
  await click("header button", "Settings and privacy");
  await settle("document.querySelector('h1')?.textContent === 'Settings and privacy'");
  check("With no course open, the top bar still offers the start page", await js("[...document.querySelectorAll('header nav button')].some(b=>b.textContent==='Start page')"));
  await click("main button", "Done, back to the start page");
  check("Done in Settings with no course open returns to the start page", await settle("document.querySelector('main')?.dataset.view === 'home'"), JSON.stringify(await heading()));
}

try {
  if (process.platform !== "win32") throw new Error("This run drives the Windows app; run it on Windows.");
  if (!fs.existsSync(exe)) throw new Error(`No debug build at ${exe}. Run "cargo build" in src-tauri first (from PowerShell).`);
  await run();
} catch (e) {
  check("The run finished", false, e.stack ?? e);
} finally {
  await killApp().catch(() => {});
  vite?.kill();
  fs.rmSync(work, { recursive: true, force: true });
}
const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed} of ${results.length} checks passed.`);
process.exit(failed ? 1 : 0);
