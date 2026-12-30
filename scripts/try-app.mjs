// Uses the installed app on Windows the way a learner does and looks at what Windows makes of it: the
// small window, the open dropdown, a word's meanings, recording oneself, a podcast, the tray, starting with Windows, the reminder and the colours left
// for the installer. For GitHub, or a Windows account without Torii: it writes to its data.
//   node scripts/try-app.mjs <folder of fukikae.exe>
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join, resolve } from "node:path";
import { setTimeout as wait } from "node:timers/promises";

const exe = join(resolve(process.argv[2]), "fukikae.exe");
const data = join(process.env.APPDATA, "app.fukikae.desktop");
const PORT = 9333;
mkdirSync("app-pictures", { recursive: true });

let failed = 0;
const check = (what, holds, seen) => {
  if (!holds) failed++;
  const line = `${holds ? "ok" : "WRONG"}: ${what}${seen === undefined ? "" : ` (${JSON.stringify(seen)})`}`;
  console.log(line);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `- ${line}\n`);
};
const powershell = (script) => execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8" }).trim();
const screen = (scale) => console.log(powershell(`.\\scripts\\windows-screen.ps1 -Width 1920 -Height 1080 -Scale ${scale}`));
async function until(what, f, seconds = 20) {
  for (let i = 0; i < seconds * 4; i++) {
    const found = await f();
    if (found) return found;
    await wait(250);
  }
  throw new Error(`waited ${seconds} s for ${what}`);
}

/** The running app, driven through the debugging port of its webview. */
class App {
  static async start(...args) {
    const app = new App();
    app.process = spawn(exe, args, { stdio: "ignore" });
    let seen;
    const page = await until("the page of the app", async () => {
      const pages = await fetch(`http://127.0.0.1:${PORT}/json`).then((r) => r.json(), (e) => ((seen = String(e.cause ?? e)), []));
      if (pages.length) seen = pages.map((p) => `${p.type} ${p.url}`);
      return pages.find((p) => p.type === "page" && p.url.includes("tauri.localhost"));
    }, 60).catch((e) => {
      console.log("seen:", seen, "running:", app.running);
      console.log(powershell(`Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR Name='fukikae.exe'" | ForEach-Object { $_.CommandLine }; Get-Content '${data}\\logs\\*' -Tail 30`));
      throw e;
    });
    app.socket = new WebSocket(page.webSocketDebuggerUrl);
    app.waiting = new Map();
    app.socket.onmessage = ({ data }) => {
      const m = JSON.parse(data);
      app.waiting.get(m.id)?.(m);
      app.waiting.delete(m.id);
    };
    await new Promise((ok, no) => ((app.socket.onopen = ok), (app.socket.onerror = no)));
    await until("the app to draw", () => app.js(`!!document.querySelector("main")`));
    return app;
  }
  send(method, params = {}) {
    const id = (this.last = (this.last ?? 0) + 1);
    return new Promise((ok, no) => {
      this.waiting.set(id, (m) => (m.error ? no(new Error(`${method}: ${m.error.message}`)) : ok(m.result)));
      this.socket.send(JSON.stringify({ id, method, params }));
    });
  }
  async js(expression) {
    const r = await this.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true });
    if (r.exceptionDetails) throw new Error(`${expression}: ${r.exceptionDetails.exception?.description ?? JSON.stringify(r.exceptionDetails.exception?.value)}`);
    return r.result.value;
  }
  call(command, args = {}) {
    return this.js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`);
  }
  window(what) {
    return this.call(`plugin:window|${what}`, { label: "main" });
  }
  async place() {
    return { ...(await this.window("outer_position")), ...(await this.window("inner_size")) };
  }
  click(selector) {
    return this.js(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) throw new Error("nothing at " + ${JSON.stringify(selector)}); e.click(); })()`);
  }
  async key(key, code, vk, modifiers = 0) {
    const text = modifiers ? {} : key === "Enter" ? { text: "\r" } : key.length === 1 ? { text: key } : {};
    await this.send("Input.dispatchKeyEvent", { type: Object.keys(text).length ? "keyDown" : "rawKeyDown", key, code, windowsVirtualKeyCode: vk, modifiers, ...text });
    await this.send("Input.dispatchKeyEvent", { type: "keyUp", key, code, windowsVirtualKeyCode: vk, modifiers });
    await wait(400);
  }
  ctrlM() {
    return this.key("m", "KeyM", 77, 2);
  }
  async go(hash) {
    await this.js(`void (location.hash = ${JSON.stringify(hash)})`);
    await wait(700);
  }
  async picture(name) {
    const { data } = await this.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(`app-pictures/${name}.png`, Buffer.from(data, "base64"));
  }
  get running() {
    return this.process.exitCode === null && this.process.signalCode === null;
  }
  async kill() {
    this.socket.close();
    this.process.kill();
    await until("the app to end", () => !this.running);
    await wait(2000);
  }
}

/** Buttons and Lines that reach out of the window. */
const OUTSIDE = `[...document.querySelectorAll("button, video, .timeline, .ja")].filter((e) => e.checkVisibility()).map((e) => [e.getAttribute("aria-label") ?? e.className, e.getBoundingClientRect()])
  .filter(([, r]) => r.width && (r.left < -1 || r.top < -1 || r.right > innerWidth + 1 || r.bottom > innerHeight + 1)).map(([name]) => name)`;
const near = (a, b, by = 2) => Math.abs(a - b) <= by;

screen(100);
// The variable for this in the environment is ignored for an administrator, which GitHub's account is.
powershell(`$at = 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments'; New-Item -Force $at | Out-Null; Set-ItemProperty $at 'fukikae.exe' '--remote-debugging-port=${PORT} --remote-allow-origins=* --use-fake-device-for-media-stream --use-fake-ui-for-media-stream'`);
let app = await App.start();
const settings = Object.fromEntries(await app.call("settings"));
check("tray, start with Windows and reminder are off at first", ["tray", "autostart", "reminder"].every((k) => settings[k] === "off"));

await until("ffmpeg and the dictionaries", async () => (await app.call("models")).filter((m) => ["ffmpeg", "words", "dictionary"].includes(m.id) && m.state === "ready").length === 3, 600);
await app.call("model_auto_pause");
const ffmpeg = join(data, "models", "ffmpeg");
const bin = readdirSync(ffmpeg, { recursive: true }).find((f) => f.endsWith("ffmpeg.exe"));
const video = resolve("app-pictures", "thu.mp4");
execFileSync(join(ffmpeg, bin), ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=1280x720:rate=25:duration=300", "-f", "lavfi", "-i", "sine=duration=300", "-c:v", "libopenh264", "-b:v", "1M", "-pix_fmt", "yuv420p", "-c:a", "aac", "-movflags", "+faststart", video]);
const times = [...Array(60)].map((_, i) => `${i + 1}\n00:${String(Math.floor((i * 5) / 60)).padStart(2, "0")}:${String((i * 5) % 60).padStart(2, "0")},000 --> 00:${String(Math.floor((i * 5 + 4) / 60)).padStart(2, "0")}:${String((i * 5 + 4) % 60).padStart(2, "0")},500\n`);
writeFileSync("app-pictures/thu.ja.srt", times.map((t) => `${t}今日は新しいお寺へ行きました。\n`).join("\n"));
writeFileSync("app-pictures/thu.vi.srt", times.map((t) => `${t}Hôm nay tôi đã đến một ngôi chùa mới.\n`).join("\n"));
const source = await app.call("import_files", { paths: [video, resolve("app-pictures/thu.ja.srt"), resolve("app-pictures/thu.vi.srt")] });

// ---------- the small window (#17) ----------

await app.go("#/home");
const before = await app.place();
await app.ctrlM();
check("Ctrl+M does nothing outside a lesson", JSON.stringify(await app.place()) === JSON.stringify(before));

/** By the names the button that changes the style has for them. */
const SIZES = { "Dải ngang": ["strip", 760, 160], Vuông: ["square", 400, 502], "Rộng có phụ đề": ["wide", 800, 362] };
const shown = async () => (await app.js(`document.querySelector('button[title="Đổi kiểu cửa sổ nhỏ"]').getAttribute("aria-label")`)).replace("Đổi kiểu, đang là ", "");
for (const scale of [100, 125, 150]) {
  screen(scale);
  await wait(1500);
  await app.go("#/home");
  await app.go(`#/study/${source}`);
  await until("the video", () => app.js(`document.querySelector("video")?.readyState >= 2`));
  await app.js(`void ((window.same = document.querySelector("video")), (window.same.muted = true))`);
  await app.click(`.play[aria-label="Phát"]`);
  await wait(1000);
  const full = await app.place();
  const tried = new Set();
  for (let i = 0; i < 3; i++) {
    if (i === 0) await app.ctrlM();
    else await app.click(`button[title="Đổi kiểu cửa sổ nhỏ"]`);
    await wait(1000);
    const now = await app.place();
    const [style, ...size] = SIZES[await shown()];
    tried.add(style);
    const [w, h] = size.map((v) => (v * scale) / 100);
    const name = `small window ${style} at ${scale}%`;
    check(`${name} has its size`, near(now.width, w) && near(now.height, h), now);
    check(`${name} is on the screen`, now.x >= 0 && now.y >= 0 && now.x + now.width <= 1920 && now.y + now.height <= 1080);
    check(`${name} shows everything`, (await app.js(OUTSIDE)).length === 0, await app.js(OUTSIDE));
    check(`${name} is on top as the setting says`, (await app.window("is_always_on_top")) === (settings.mini_on_top === "on"));
    const at = await app.js(`window.same.currentTime`);
    await wait(1500);
    check(`${name} plays the same video on`, await app.js(`window.same === document.querySelector("video") && !window.same.paused && window.same.currentTime > ${at}`));
    await app.picture(`mini-${style}-${scale}`);
  }
  check("all three styles were tried", tried.size === 3);
  await app.click(`button[aria-label="Câu sau"]`);
  await app.click(`button[aria-label="Câu trước"]`);
  await app.click(`.play`);
  check("pauses from the small window", await app.js(`window.same.paused`));
  await app.ctrlM();
  await wait(1000);
  check(`back in its size and place at ${scale}%`, JSON.stringify(await app.place()) === JSON.stringify(full), [full, await app.place()]);
  check("and no longer on top", !(await app.window("is_always_on_top")));
}
screen(100);
await wait(1500);
await app.ctrlM();
await wait(800);
const [last] = SIZES[await shown()];
check("the last style is remembered", Object.fromEntries(await app.call("settings")).mini_style === last, last);
await app.kill();
app = await App.start();
const reopened = await app.place();
check("closed while small, it opens at its usual size", near(reopened.width, 1360) && near(reopened.height, 860), reopened);

// ---------- the open dropdown (#28) and the installer's colours (#42) ----------

const LUMINANCE = `const lum = (c) => { const [r, g, b] = c.match(/[\\d.]+/g).map((v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
  const contrast = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };`;
await app.go("#/settings/look");
check("this WebView2 draws the list in the theme", await app.js(`CSS.supports("appearance", "base-select")`));
const themes = await app.js(`document.querySelectorAll(".theme").length`);
check("13 themes", themes === 13, themes);
const ini = () => (existsSync(join(data, "installer-theme.ini")) ? readFileSync(join(data, "installer-theme.ini"), "utf8") : "");
for (let i = 0; i < themes; i++) {
  await app.js(`document.querySelectorAll(".theme")[${i}].click()`);
  await wait(600);
  await app.js(`(() => { const s = document.querySelector('select[aria-label="Font giao diện"]'); s.scrollIntoView({ block: "center" }); s.focus(); s.showPicker(); })()`);
  await wait(400);
  const seen = await app.js(`(() => { ${LUMINANCE}
    const s = document.querySelector('select[aria-label="Font giao diện"]'), list = getComputedStyle(s, "::picker(select)"), probe = document.createElement("i");
    probe.style.color = "var(--surface)"; document.body.append(probe); const surface = getComputedStyle(probe).color; probe.remove();
    const options = [...s.options].map((o) => o.getBoundingClientRect());
    return { name: document.querySelectorAll(".theme")[${i}].getAttribute("aria-label"), open: s.matches(":open"), surface: list.backgroundColor === surface, contrast: contrast(getComputedStyle(s.options[0]).color, list.backgroundColor),
      inside: options.every((r) => r.top >= 0 && r.bottom <= innerHeight && r.height > 0), bold: getComputedStyle(s.selectedOptions[0]).fontWeight, bg: getComputedStyle(document.documentElement).getPropertyValue("--bg").trim() || document.documentElement.style.background, mode: ${"`"}\${document.querySelectorAll(".theme")[${i}].getAttribute("aria-label").endsWith("tối") ? "dark" : "light"}${"`"} };
  })()`);
  check(`dropdown in ${seen.name}`, seen.open && seen.surface && seen.contrast >= 4.5 && seen.inside && seen.bold === "700", seen);
  if (i === 0 || i === themes - 1) await app.picture(`dropdown-${i}`);
  await app.key("Escape", "Escape", 27);
  const left = ini();
  check(`the installer gets ${seen.name}`, left.includes(`mode=${seen.mode}`) && left.toLowerCase().split(`[${seen.mode}]`)[1]?.includes(`background=${seen.bg.toLowerCase()}`), seen.bg);
}
const font = `document.querySelector('select[aria-label="Font giao diện"]')`;
const value = await app.js(`${font}.value`);
const open = () => app.js(`(() => { ${font}.focus(); ${font}.showPicker(); })()`);
await open();
await app.key("End", "End", 35);
await app.key("Escape", "Escape", 27);
check("Esc closes the list and changes nothing", await app.js(`${font}.value === ${JSON.stringify(value)} && !${font}.matches(":open") && document.activeElement === ${font}`));
await open();
await app.key("End", "End", 35);
await app.key("Enter", "Enter", 13);
check("End and Enter pick the last one", await app.js(`${font}.selectedIndex === ${font}.options.length - 1 && !${font}.matches(":open")`));
await open();
await app.key("Home", "Home", 36);
await app.key("Enter", "Enter", 13);
check("Home and Enter pick the first one", await app.js(`${font}.selectedIndex === 0`));
await app.call("set_setting", { key: "accent_color", value: "#6CC8FF" });
await app.js(`[...document.querySelectorAll('[aria-label="Màu nhấn"] *')].find((e) => e.textContent.trim() === "Tự chọn").click()`);
await wait(700);
check("the installer gets the learner's own accent", ini().includes("accent="), ini().match(/accent=\S+/g));
await app.go(`#/study/${source}`);
await until("the speed", () => app.js(`!!document.querySelector('select[aria-label="Tốc độ"]')`));
await app.js(`(() => { const s = document.querySelector('select[aria-label="Tốc độ"]'); s.focus(); s.showPicker(); })()`);
await wait(500);
check("the speed list opens inside the window", await app.js(`[...document.querySelector('select[aria-label="Tốc độ"]').options].every((o) => { const r = o.getBoundingClientRect(); return r.height > 0 && r.top >= 0 && r.bottom <= innerHeight; })`));
await app.picture("dropdown-speed");
await app.key("Escape", "Escape", 27);

// ---------- what a word means (ADR 0017) ----------

await app.js(`(() => {
  const written = (e) => { const c = e.cloneNode(true); c.querySelectorAll("rt, rp, small").forEach((r) => r.remove()); return c.textContent; };
  const word = [...document.querySelectorAll("main button")].find((b) => written(b) === "新しい");
  if (!word) throw new Error("no 新しい to press");
  word.click();
})()`);
await until("the Lookup", () => app.js(`!!document.querySelector(".lookup .sense")`));
const lookup = () => app.js(`document.querySelector(".lookup").innerText`);
const vietnamese = await lookup();
check("新しい in Vietnamese", vietnamese.includes("tính từ đuôi い") && vietnamese.includes("hiện đại") && vietnamese.includes("Dịch máy") && !vietnamese.includes("up-to-date"), vietnamese);
await app.click(".lookup .meaning");
await wait(300);
const written = await app.js(`document.querySelector(".lookup .field").value`);
check("a pressed meaning is the learner's own", written === "mới", written);
await app.click(".lookup .sense-foot .link-btn");
await wait(300);
check("English is one press away", (await lookup()).includes("up-to-date"));
await app.picture("lookup");

// ---------- recording oneself in Shadowing, with the webview's pretend microphone that beeps ----------

await app.go("#/home");
await app.go(`#/study/${source}`);
await until("the lesson", () => app.js(`!!document.querySelector(".tab")`));
await app.js(`[...document.querySelectorAll(".tab")].find((t) => t.textContent === "Shadowing").click()`);
await until("the button to record", () => app.js(`!!document.querySelector(".rec")`));
await app.click(".rec");
const moves = await until("the waveform to move", () => app.js(`[...document.querySelectorAll(".live rect")].some((r) => Number(r.getAttribute("height")) > 5)`)).catch(() => false);
check("the waveform follows the microphone", moves);
await app.picture("shadowing-recording");
await app.click(".rec");
const drawn = await until("the Recording's own waveform", () => app.js(`document.querySelectorAll(".takes li .wave rect").length > 0`)).catch(() => false);
check("a kept Recording shows its waveform, read from its file", drawn);
await app.picture("shadowing");
const recordingFiles = () => (existsSync(join(data, "recordings")) ? readdirSync(join(data, "recordings"), { recursive: true }).filter((f) => f.endsWith(".webm")).length : 0);
check("its file is there", recordingFiles() === 1, recordingFiles());
await app.click(`button[aria-label="Xoá bản ghi mới nhất"]`);
const erased = await until("the file to go", () => recordingFiles() === 0, 10).catch(() => false);
check("deleting it removes its file", erased);

// ---------- a podcast (#57), from a server in this script ----------

const sound = resolve("app-pictures", "tap.mp3");
const cover = resolve("app-pictures", "bia.jpg");
// A changing bitrate without a table of contents, which a browser by itself seeks badly.
execFileSync(join(ffmpeg, bin), ["-v", "error", "-y", "-f", "lavfi", "-i", "aevalsrc=if(lt(mod(t\\,20)\\,10)\\,0.4*sin(2000*t)\\,0.01*random(0)):d=600:s=44100", "-c:a", "libmp3lame", "-q:a", "4", "-write_xing", "0", sound]);
execFileSync(join(ffmpeg, bin), ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=1400x1400:duration=1", "-frames:v", "1", cover]);
const clock = (s) => `00:${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}.000`;
const spoken = `WEBVTT\n\n${[...Array(120)].map((_, i) => `${clock(i * 5)} --> ${clock(i * 5 + 4)}\n今日は新しいお寺へ行きました。\n`).join("\n")}`;
const server = createServer((ask, answer) => {
  const at = `http://127.0.0.1:${server.address().port}`;
  const pages = {
    "/feed.xml": () => ["application/rss+xml", `<?xml version="1.0"?><rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd" xmlns:podcast="https://podcastindex.org/namespace/1.0"><channel><title>やさしい日本語</title><itunes:author>Torii</itunes:author><description>ゆっくり話します。</description><itunes:image href="${at}/bia.jpg"/>
      <item><guid>1</guid><title>お寺の話</title><pubDate>Sun, 20 Dec 2026 09:00:00 +0900</pubDate><itunes:duration>10:00</itunes:duration><enclosure url="${at}/tap.mp3" type="audio/mpeg" length="1"/><podcast:transcript url="${at}/tap.vtt" type="text/vtt" language="ja"/></item></channel></rss>`],
    "/tap.mp3": () => ["audio/mpeg", readFileSync(sound)],
    "/bia.jpg": () => ["image/jpeg", readFileSync(cover)],
    "/tap.vtt": () => ["text/vtt", spoken],
  };
  const page = pages[ask.url]?.();
  if (!page) return void answer.writeHead(404).end();
  answer.writeHead(200, { "content-type": page[0] }).end(page[1]);
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const feed = `http://127.0.0.1:${server.address().port}/feed.xml`;
await app.go("#/podcasts");
// Only with the keyboard, as somebody without a mouse has to.
await app.js(`document.querySelector('input[aria-label="Tên podcast hoặc link"]').focus()`);
await app.send("Input.insertText", { text: feed });
await app.key("Enter", "Enter", 13);
await until("the Podcast", () => app.js(`!!document.querySelector(".episode")`));
await until("its picture", () => app.js(`document.querySelector(".show-head img")?.naturalWidth > 0`));
const press = async (label) => {
  await app.js(`[...document.querySelectorAll("button")].find((b) => (b.getAttribute("aria-label") ?? b.textContent.trim()) === ${JSON.stringify(label)}).focus()`);
  await app.key("Enter", "Enter", 13);
};
await press("Theo dõi");
await until("following", async () => (await app.call("podcasts")).followed.length === 1);
await app.picture("podcast");
await press("Học お寺の話");
await until("the Episode in Study", () => app.js(`document.querySelector("audio")?.readyState >= 2`), 90);
server.close();
server.closeAllConnections();
const heard = `document.querySelector("audio")`;
const length = await app.js(`${heard}.duration`);
check("the whole Episode is there", near(length, 600, 1), length);
check("its transcript became Lines", (await app.call("study", { id: Number((await app.js("location.hash")).split("/")[2]) })).lines.length === 120);
check("its picture is whole", await app.js(`(() => { const r = document.querySelector(".episode-art .cover").getBoundingClientRect(); return Math.abs(r.width - r.height) < 2 && r.height > 100; })()`));
await app.js(`void (${heard}.muted = true)`);
await app.click(`.play[aria-label="Phát"]`);
// Loud for ten seconds, silent for ten: the level says where the sound really is.
// A second element plays the same file: one from another origin gives its sound away only when asked with CORS.
const loud = `(async (at) => { const a = (window.ear ??= Object.assign(new Audio(), { crossOrigin: "anonymous", src: ${heard}.src }));
  if (!a.near) { const x = new AudioContext(), s = x.createMediaElementSource(a); a.near = x.createAnalyser(); s.connect(a.near); a.near.connect(x.destination); await x.resume(); await a.play(); }
  a.currentTime = at; await new Promise((ok) => (a.onseeked = ok)); await new Promise((ok) => setTimeout(ok, 700));
  const v = new Float32Array(a.near.fftSize); a.near.getFloatTimeDomainData(v); return Math.max(...v) > 0.1; })`;
const seeks = [];
for (const at of [401, 411, 508.5, 518.5, 101, 111]) seeks.push(await app.js(`${loud}(${at})`));
await app.js(`window.ear.pause()`);
check("it seeks to the exact place without a network", JSON.stringify(seeks) === "[true,false,true,false,true,false]", seeks);
await app.picture("podcast-study");
await app.click(`.play[aria-label="Dừng"], .play`);
await app.go("#/podcasts");
await wait(1000);
check("the followed Podcast is there without a network", (await app.js(`document.querySelector("main").innerText`)).includes("やさしい日本語"));

// ---------- tray, start with Windows, reminder (#24) ----------

// For an administrator, which GitHub's account is, the entry is for the whole computer.
const RUN = ":\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const startsWithWindows = (name = "Torii") => powershell(`foreach ($root in 'HKCU', 'HKLM') { (Get-ItemProperty ($root + '${RUN}') -ErrorAction SilentlyContinue).${name} }`);
await app.go("#/settings/learning");
await app.click(`[aria-label="Mở cùng Windows"]`);
await wait(1000);
check("Windows starts it hidden", startsWithWindows().includes("--hidden"), startsWithWindows());
await app.click(`[aria-label="Đóng cửa sổ thì thu xuống khay"]`);
await wait(1000);
await app.click(`.win-close`);
await wait(1500);
check("closing leaves it in the tray", app.running && !(await app.window("is_visible")));
const second = spawn(exe, [], { stdio: "ignore" });
await wait(5000);
check("a second start brings the window back and ends", second.exitCode !== null && (await app.window("is_visible")), second.exitCode);
await app.kill();
// As it was left there when the app was called Fukikae (ADR 0019).
powershell(`foreach ($root in 'HKCU', 'HKLM') { if (-not (Test-Path ($root + '${RUN}'))) { New-Item -Force ($root + '${RUN}') | Out-Null }; Set-ItemProperty ($root + '${RUN}') 'Fukikae' '"${exe}" --hidden' }`);
app = await App.start("--hidden");
await wait(2000);
check("under its present name only", startsWithWindows("Fukikae") === "" && startsWithWindows().includes("--hidden"));
check("started with Windows it waits in the tray", app.running && !(await app.window("is_visible")));

const study = await app.call("study", { id: source });
await app.call("save_word", { lemma: "お寺", reading: "おてら", meaningVi: "ngôi chùa", lineId: study.lines[0].id, atMs: null });
check("a Card is due", (await app.call("review_queue")).length === 1);
await app.call("set_setting", { key: "reminder_time", value: "00:00" });
await app.call("set_setting", { key: "reminder", value: "on" });
const toasts = () => powershell(`[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; @([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('app.fukikae.desktop')).Count`);
await wait(75_000);
const log = readFileSync(join(data, "logs", "torii.log"), "utf8");
check("it reminded once, although it looked twice", toasts() === "1" && !log.includes("thông báo nhắc ôn"), toasts());
await app.go("#/settings/learning");
await app.click(`[aria-label="Đóng cửa sổ thì thu xuống khay"]`);
await wait(1500);
check("without the tray the window comes back", await app.window("is_visible"));
await app.click(`[aria-label="Mở cùng Windows"]`);
await wait(1000);
check("Windows no longer starts it", startsWithWindows() === "");
await app.go("#/review");
await wait(1000);
await app.picture("review");
await app.click(`.win-close`);
await until("the app to end", () => !app.running).catch(() => {});
check("closing without the tray ends it", !app.running);

// ---------- updating itself (ADR 0022), to a pretend 99.0.0 that is this same installer ----------

const setup = readdirSync(".").find((f) => f.endsWith("-setup.exe"));
const bytes = readFileSync(setup);
let digest = "0".repeat(64);
const releases = createServer((ask, answer) => {
  if (ask.url === "/setup") return void answer.writeHead(200, { "content-length": bytes.length }).end(bytes);
  answer.end(JSON.stringify({ tag_name: "v99.0.0", assets: [{ name: setup, size: bytes.length, digest: `sha256:${digest}`, browser_download_url: `http://127.0.0.1:${releases.address().port}/setup` }] }));
});
await new Promise((ok) => releases.listen(0, "127.0.0.1", ok));
process.env.TORII_RELEASES = `http://127.0.0.1:${releases.address().port}/`;
const LISTED = "HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Fukikae";
const listed = () => powershell(`(Get-ItemProperty '${LISTED}').DisplayVersion`);
const version = listed();
powershell(`Set-ItemProperty '${LISTED}' DisplayVersion '0.0.1'`);
app = await App.start();
const words = (await app.call("saved_words")).length;
const said = () => app.js(`document.querySelector("main").innerText`);
const pressUpdate = () => app.js(`[...document.querySelectorAll("main button")].find((b) => b.textContent.trim() === "Cập nhật").click()`);
await app.go("#/settings/update");
await until("the new version", async () => (await said()).includes("Có bản 99.0.0"));
await app.picture("update");
await pressUpdate();
await until("the refusal", async () => (await said()).includes("không đúng với bản đã phát hành"), 60);
check("an installer with another sha256 is not run", app.running && listed() === "0.0.1");
digest = createHash("sha256").update(bytes).digest("hex");
await app.js(`[...document.querySelectorAll(".tab")].find((t) => t.textContent === "Dữ liệu").click()`);
await app.go("#/settings/update");
await until("the new version again", async () => (await said()).includes("Có bản 99.0.0"));
const first = app.process.pid;
await pressUpdate();
await until("Torii to close", () => !app.running, 60);
const now = () => powershell(`(Get-Process fukikae -ErrorAction SilentlyContinue).Id`);
const opened = await until("Torii to open again by itself", now, 90).catch(() => "");
check("it closes, is installed and opens again by itself", opened !== "" && opened !== String(first), opened);
check("the installer did its work", listed() === version, listed());
releases.close();
await wait(5000);
if (opened) powershell(`Stop-Process -Id ${opened.split(/\s+/).join(",")} -Force`);
await wait(3000);
app = await App.start();
check("with everything the learner had", (await app.call("saved_words")).length === words && words > 0, words);
await app.kill();

if (failed) {
  console.log(`${failed} WRONG`);
  process.exit(1);
}
process.exit(0);
