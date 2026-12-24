#!/usr/bin/env node
// Open one saved Rysmo fixture in Chromium and capture its renderer/UI state.
import {createHash} from "node:crypto";
import {createServer} from "node:http";
import {readFile, mkdir, writeFile} from "node:fs/promises";
import {resolve, extname, sep} from "node:path";
import {fileURLToPath} from "node:url";
import {chromium} from "../tests/web/node_modules/playwright/index.mjs";
import {launchBrowser} from "../tests/web/browser-launch.mjs";

const root = resolve(fileURLToPath(new URL("../", import.meta.url)));
const dist = resolve(process.argv[2] || resolve(root, "target/eframe-web"));
const fixturePath = resolve(process.argv[3] || resolve(root, "docs/verification/eframe-cross-browser-box-hole-current-2026-12-05.rysmo"));
const outputDir = resolve(process.argv[4] || resolve(root, "docs/verification/eframe-chromium-box-hole-current-2026-12-05"));
const waitTimeout = Number(process.env.RYSMO_FIXTURE_SMOKE_TIMEOUT_MS || 30000);
const fixtureText = await readFile(fixturePath, "utf8");
const fixture = JSON.parse(fixtureText);
const wasmPath = resolve(dist, "rysmo_eframe_web_bg.wasm");
const wasm = await readFile(wasmPath);
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const mime = {".html":"text/html", ".js":"text/javascript", ".mjs":"text/javascript", ".wasm":"application/wasm", ".svg":"image/svg+xml", ".png":"image/png", ".ico":"image/x-icon"};
await mkdir(outputDir, {recursive:true});

let server, browser, page;
const errors = [], consoleErrors = [];
const result = {
  checked_at_utc: new Date().toISOString(),
  wasm: {bytes:wasm.length, sha256:hash(wasm)},
  fixture: {path:fixturePath, sha256:hash(Buffer.from(fixtureText)), faces:fixture.faces.length, edges:fixture.edges.length},
  launch_backend_request: process.env.RYSMO_WEBGL_BACKEND || "swiftshader",
};

try {
  server = createServer(async (req, res) => {
    try {
      const path = resolve(dist, "." + decodeURIComponent(new URL(req.url, "http://localhost").pathname.replace(/\/$/, "/index.html")));
      if (!path.startsWith(dist + sep)) { res.writeHead(403).end(); return; }
      const bytes = await readFile(path);
      res.writeHead(200, {"Content-Type":mime[extname(path)] || "application/octet-stream", "Cache-Control":"no-store"}).end(bytes);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise((ok, fail) => { server.once("error", fail); server.listen(0, "127.0.0.1", ok); });
  browser = await launchBrowser(chromium);
  const context = await browser.newContext({viewport:{width:1280,height:800}, deviceScaleFactor:1});
  page = await context.newPage();
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => { if (message.type() === "error") consoleErrors.push(message.text()); });
  await page.addInitScript(() => {
    window.showOpenFilePicker = undefined;
    window.__rysmoOpenTrace = [];
    window.__rysmoNextOpenFile = null;
    window.addEventListener("keydown", event => {
      if (event.ctrlKey && event.key.toLowerCase() === "o") window.__rysmoOpenTrace.push(`shortcut:${event.target?.tagName}`);
    }, true);
    const nativeClick = HTMLInputElement.prototype.click;
    HTMLInputElement.prototype.click = function() {
      const selected = window.__rysmoNextOpenFile;
      if (this.type === "file") window.__rysmoOpenTrace.push(`input:${this.accept}:selected=${Boolean(selected)}`);
      if (this.type === "file" && this.accept.includes(".rysmo") && selected) {
        window.__rysmoNextOpenFile = null;
        const transfer = new DataTransfer();
        transfer.items.add(new File([selected.text], selected.name, {type:"application/json"}));
        this.files = transfer.files;
        this.dispatchEvent(new Event("change", {bubbles:true}));
        return;
      }
      return nativeClick.call(this);
    };
  });

  const base = `http://127.0.0.1:${server.address().port}`;
  result.url = `${base}/index.html?demo&diagnostics`;
  result.stage = "page-load";
  await page.goto(result.url, {waitUntil:"domcontentloaded", timeout:waitTimeout});
  result.stage = "initial-editor-ready";
  await page.waitForFunction(() => document.getElementById("loading-status")?.dataset.tool, undefined, {timeout:waitTimeout});
  result.stage = "install-file-input-fallback";
  await page.evaluate(({text,name}) => { window.__rysmoNextOpenFile = {text,name}; }, {text:fixtureText,name:fixturePath.split("/").at(-1)});
  await page.locator("#rysmo-canvas").focus();
  result.stage = "open-shortcut";
  await page.keyboard.press("Control+o");
  await page.locator("#rysmo-canvas").focus();
  const fileName = fixturePath.split("/").at(-1);
  result.stage = "fixture-opened";
  await page.waitForFunction(name => document.getElementById("loading-status")?.dataset.model?.replaceAll("\\", "/").split("/").at(-1) === name, fileName, {timeout:waitTimeout});
  result.stage = "fixture-rendered";
  await page.waitForFunction(() => /ready · [1-9][0-9]* triangles/.test(document.getElementById("loading-status")?.textContent || ""), undefined, {timeout:waitTimeout});
  await page.waitForTimeout(2200);
  const state = await page.evaluate(() => {
    const status = document.getElementById("loading-status");
    const canvas = document.getElementById("rysmo-canvas");
    const diagnostics = document.getElementById("web-diagnostics");
    const gl = canvas?.getContext("webgl2");
    const debug = gl?.getExtension("WEBGL_debug_renderer_info");
    return {
      status:status?.textContent || "",
      dataset:status ? {...status.dataset} : {},
      editor:diagnostics?.dataset.editor || "",
      rendererBackend:canvas?.dataset.wgpuBackend || null,
      glRenderer:gl ? gl.getParameter(debug?.UNMASKED_RENDERER_WEBGL || gl.RENDERER) : null,
      canvas:canvas ? {width:canvas.width,height:canvas.height} : null,
      viewport:{width:innerWidth,height:innerHeight},
    };
  });
  result.browser = browser.version();
  result.state = state;
  result.actual_gl_renderer = state.glRenderer;
  result.page_errors = errors;
  result.console_errors = consoleErrors;
  const expectedTopology = `Model: ${fixture.faces.length} faces / ${fixture.edges.length} edges`;
  if (!state.editor.includes(expectedTopology)) throw new Error(`Unexpected topology; expected ${expectedTopology}, got ${state.editor}`);
  if (state.dataset.dirty !== "false") throw new Error("Opening the saved fixture unexpectedly dirtied the document");
  // A missing value is NaN, which no comparison accepts.
  if (!(Math.abs(Number(state.dataset.cameraDistance) - fixture.camera.distance) <= 1e-6)) throw new Error("Saved camera distance was not restored");
  if (!(Math.abs(Number(state.dataset.cameraYaw) - fixture.camera.yaw) <= 1e-6)) throw new Error("Saved camera yaw was not restored");
  if (errors.length || consoleErrors.length) throw new Error(`Browser errors: ${JSON.stringify({errors,consoleErrors})}`);

  await page.evaluate(() => {
    document.getElementById("web-diagnostics")?.remove();
    [...document.querySelectorAll("button")].filter(button => ["Reset profile","View profile","Download profile"].includes(button.textContent)).forEach(button => button.parentElement.remove());
  });
  const screenshot = resolve(outputDir, "chromium-fixture.png");
  await page.screenshot({path:screenshot, animations:"disabled"});
  result.screenshot = screenshot;
  result.screenshot_sha256 = hash(await readFile(screenshot));
  result.status = "passed";
} catch (error) {
  result.status = "failed";
  result.error = `${error.name}: ${error.message}`;
  result.page_errors = errors;
  result.console_errors = consoleErrors;
  result.state_at_failure = await page?.evaluate(() => {
    const status = document.getElementById("loading-status");
    return {text:status?.textContent || "", dataset:status ? {...status.dataset} : {}, fileInputs:[...document.querySelectorAll('input[type="file"]')].map(input=>({accept:input.accept,hidden:input.hidden})),openTrace:window.__rysmoOpenTrace,nextOpenFile:window.__rysmoNextOpenFile};
  }).catch(() => null);
} finally {
  await browser?.close();
  if (server) await new Promise(ok => server.close(ok));
  await writeFile(resolve(outputDir, "report.json"), `${JSON.stringify(result,null,2)}\n`);
}

console.log(JSON.stringify(result,null,2));
if (result.status !== "passed") process.exitCode = 1;
