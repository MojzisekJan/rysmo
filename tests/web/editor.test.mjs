// Real eframe editor workflows in Chromium with software or hardware WebGL2.
import {after, before, test} from "node:test";
import assert from "node:assert/strict";
import {createServer} from "node:http";
import {readFile, mkdir, rm, writeFile} from "node:fs/promises";
import {resolve, extname, sep} from "node:path";
import {fileURLToPath} from "node:url";
import {launchBrowser} from "./browser-launch.mjs";
const {chromium} = await import(process.env.RYSMO_PLAYWRIGHT_MODULE || "playwright");
const root = resolve(fileURLToPath(new URL("../../", import.meta.url)));
const dist = resolve(process.env.RYSMO_WEB_DIST || resolve(root, "target/eframe-web"));
const artifacts = resolve(process.env.RYSMO_WEB_TEST_ARTIFACTS || resolve(root, "target/eframe-web-tests"));
const mime = {".html":"text/html", ".js":"text/javascript", ".mjs":"text/javascript", ".wasm":"application/wasm", ".svg":"image/svg+xml", ".png":"image/png", ".ico":"image/x-icon"};
let server, base;
before(async () => {
  await readFile(resolve(dist, "index.html"));
  await rm(artifacts, {recursive:true, force:true});
  await mkdir(artifacts, {recursive:true});
  server = createServer(async (req, res) => {
    try {
      const path = resolve(dist, "." + decodeURIComponent(new URL(req.url, "http://localhost").pathname.replace(/\/$/, "/index.html")));
      if (!path.startsWith(dist + sep)) { res.writeHead(403).end(); return; }
      const bytes = await readFile(path);
      res.writeHead(200, {"Content-Type":mime[extname(path)] || "application/octet-stream", "Cache-Control":"no-store"}).end(bytes);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise((ok, fail) => { server.once("error", fail); server.listen(0, "127.0.0.1", ok); });
  base = `http://127.0.0.1:${server.address().port}`;
});
after(async () => {
  if (server) await new Promise(ok => server.close(ok));
});
async function editor(t, query="demo&diagnostics", contextOptions={}) {
  // Isolate software-GPU resources as well as browser storage between scenarios.
  const browser = await launchBrowser(chromium);
  let page;
  const errors = [];
  t.after(async () => {
    if (page) await page.screenshot({path:resolve(artifacts, t.name.replace(/\W+/g,"-") + ".png"), timeout:10000}).catch(()=>{});
    await browser.close();
    assert.deepEqual(errors, [], "The editor must not raise browser exceptions");
  });
  const context = await browser.newContext({viewport:{width:1280,height:800}, deviceScaleFactor:1, acceptDownloads:true, ...contextOptions});
  page = await context.newPage();
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => { if (message.type() === "error") errors.push(message.text()); });
  // Exercise the file input/download fallback used by browsers without native pickers.
  await page.addInitScript(() => {
    window.__rysmoOpenTrace = [];
    window.__rysmoKeyTrace = [];
    window.addEventListener("keydown", event => {
      if (event.ctrlKey && event.key.toLowerCase() === "o") window.__rysmoOpenTrace.push(`shortcut:${event.target?.tagName}`);
      if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === "s") window.__rysmoOpenTrace.push(`save:${event.target?.tagName}`);
      if ((event.ctrlKey || event.metaKey) && ["z", "y"].includes(event.key.toLowerCase())) {
        window.__rysmoKeyTrace.push(`${event.ctrlKey ? "Control" : "Command"}${event.shiftKey ? "+Shift" : ""}+${event.key}:${event.target?.id || event.target?.tagName}`);
      }
    }, true);
    window.showOpenFilePicker = undefined;
    window.showSaveFilePicker = undefined;
    window.__rysmoNextOpenFile = null;
    window.__rysmoNextImage = null;
    if (new URLSearchParams(location.search).has("screenreader-test")) {
      window.__rysmoSpoken = [];
      Object.defineProperty(window, "speechSynthesis", {
        configurable:true,
        value:{cancel(){}, speak(utterance){window.__rysmoSpoken.push(utterance.text);}},
      });
    }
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
      const image = window.__rysmoNextImage;
      if (this.type === "file" && this.accept.includes("image/") && image) {
        window.__rysmoNextImage = null;
        const transfer = new DataTransfer();
        transfer.items.add(new File([Uint8Array.from(atob(image.base64), c => c.charCodeAt(0))], image.name, {type:"image/png"}));
        this.files = transfer.files;
        this.dispatchEvent(new Event("change", {bubbles:true}));
        return;
      }
      return nativeClick.call(this);
    };
  });
  await page.goto(`${base}/?${query}`, {timeout:240000});
  await page.waitForFunction(() => { const e = document.getElementById("loading-status"); return e?.dataset.model && e?.dataset.tool; }, undefined, {timeout:240000});
  await page.locator("#rysmo-canvas").focus();
  await state(page, /ready · .* triangles/);
  return page;
}
async function state(page, pattern) {
  await page.waitForFunction(source => { const e = document.getElementById("loading-status"); return new RegExp(source).test(`${e?.textContent || ""} ${JSON.stringify(e?.dataset || {})}`); }, pattern.source, {timeout:30000});
}
async function editorState(page, pattern) {
  await page.waitForFunction(source => new RegExp(source).test(document.getElementById("web-diagnostics")?.dataset.editor || ""), pattern.source, {timeout:30000});
}
async function settleFrame(page) {
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
}
async function cameraState(page) {
  return page.locator("#loading-status").evaluate(el => ({yaw:Number(el.dataset.cameraYaw), distance:Number(el.dataset.cameraDistance)}));
}
async function open(page, text, name="browser-test.rysmo") {
  await page.evaluate(({text, name}) => { window.__rysmoNextOpenFile = {text, name}; }, {text, name});
  await page.keyboard.press("Control+o");
  await page.locator("#rysmo-canvas").focus();
  try {
    await page.waitForFunction(name => {
      const e = document.getElementById("loading-status");
      return e?.dataset.model?.replaceAll("\\", "/").split("/").at(-1) === name;
    }, name, {timeout:120000});
  } catch (error) {
    const state = await page.evaluate(() => {
      const e = document.getElementById("loading-status");
      return {text:e?.textContent, model:e?.dataset.model, dirty:e?.dataset.dirty,
        tool:e?.dataset.tool, trace:window.__rysmoOpenTrace,
        inputs:[...document.querySelectorAll('input[type="file"]')].map(i=>({accept:i.accept,hidden:i.hidden}))};
    }).catch(() => null);
    throw new Error(`${error.message}; open state: ${JSON.stringify(state)}`);
  }
}
async function click(page, x, y) {
  // The renderer computes geometric inference on pointer movement. Let it
  // process the target before the click so multi-step tools do not receive a
  // stale hit point when running under a busy software GPU.
  await page.mouse.move(x, y, {steps:2});
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
  await page.mouse.click(x, y);
  // Let the canvas consume this gesture before sending the next one.
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
}
async function historyShortcut(page, chord) {
  await page.keyboard.press(chord);
  // Wait for the eframe event loop to consume the chord before starting the
  // next browser action; a following Save As can otherwise overtake it when
  // SwiftShader is under load.
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
}
async function searchCommand(page, command) {
  await page.locator("#rysmo-canvas").focus();
  await page.keyboard.press("Shift+s");
  await settleFrame(page);
  await page.keyboard.type(command);
  await page.keyboard.press("Enter");
  await settleFrame(page);
}
async function drag(page, fromX, fromY, toX, toY) {
  await page.mouse.move(fromX, fromY);
  await page.mouse.down();
  await page.mouse.move(toX, toY, {steps:8});
  await page.mouse.up();
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
}
async function save(page) {
  const pending = page.waitForEvent("download", {timeout:30000});
  await page.evaluate(() => {
    window.__rysmoSavedBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoSavedBlob = blob;
      return createObjectURL(blob);
    };
  });
  await page.locator("#rysmo-canvas").press("Control+Shift+s");
  let download;
  try {
    download = await pending;
  } catch (error) {
    const state = await page.evaluate(() => ({
      trace:window.__rysmoOpenTrace,
      activeElement:document.activeElement?.id || document.activeElement?.tagName,
      model:document.getElementById("loading-status")?.dataset.model,
      dirty:document.getElementById("loading-status")?.dataset.dirty,
      blobBytes:window.__rysmoSavedBlob?.size ?? null,
    })).catch(() => null);
    throw new Error(`${error.message}; Save As state: ${JSON.stringify(state)}`);
  }
  assert.equal(await download.failure(), null);
  assert.match(download.suggestedFilename(), /\.rysmo$/i);
  await page.waitForFunction(() => window.__rysmoSavedBlob instanceof Blob, undefined, {timeout:30000});
  const text = await page.evaluate(() => window.__rysmoSavedBlob.text());
  const doc = JSON.parse(text);
  assert.equal(doc.format, "rysmo");
  return doc;
}
function assertCameraNear(actual, expected, message) {
  assert.equal(actual.parallel, expected.parallel, `${message}: projection`);
  for (const key of ["distance", "yaw", "pitch", "roll", "fov_y", "eye_base_z"]) {
    assert.ok(Math.abs(actual[key] - expected[key]) < 1e-8, `${message}: ${key} differs (${actual[key]} vs ${expected[key]})`);
  }
  for (let axis = 0; axis < 3; axis++) {
    assert.ok(Math.abs(actual.target[axis] - expected.target[axis]) < 1e-8, `${message}: target axis ${axis} differs`);
  }
}
function triangleGlb() {
  const binary = Buffer.alloc(36);
  [[0, 0, 0], [2, 0, 0], [0, 1, 0]].flat().forEach((value, index) => binary.writeFloatLE(value, index * 4));
  const json = Buffer.from(JSON.stringify({
    asset:{version:"2.0"},
    scene:0,
    scenes:[{nodes:[0]}],
    nodes:[{mesh:0}],
    meshes:[{primitives:[{attributes:{POSITION:0},mode:4}]}],
    buffers:[{byteLength:binary.length}],
    bufferViews:[{buffer:0,byteOffset:0,byteLength:binary.length,target:34962}],
    accessors:[{bufferView:0,componentType:5126,count:3,type:"VEC3",min:[0,0,0],max:[2,1,0]}]
  }));
  const jsonPadding = (4 - json.length % 4) % 4;
  const paddedJson = Buffer.concat([json, Buffer.alloc(jsonPadding, 0x20)]);
  const header = Buffer.alloc(12);
  header.write("glTF", 0, "ascii");
  header.writeUInt32LE(2, 4);
  header.writeUInt32LE(12 + 8 + paddedJson.length + 8 + binary.length, 8);
  const jsonHeader = Buffer.alloc(8);
  jsonHeader.writeUInt32LE(paddedJson.length, 0);
  jsonHeader.writeUInt32LE(0x4e4f534a, 4);
  const binaryHeader = Buffer.alloc(8);
  binaryHeader.writeUInt32LE(binary.length, 0);
  binaryHeader.writeUInt32LE(0x004e4942, 4);
  return Buffer.concat([header, jsonHeader, paddedJson, binaryHeader, binary]);
}
async function recoverySnapshot(page) {
  return page.evaluate(async () => {
    const request = indexedDB.open("rysmo", 1);
    const db = await new Promise((ok, fail) => { request.onsuccess = () => ok(request.result); request.onerror = () => fail(request.error); });
    try {
      const store = db.transaction("state").objectStore("state");
      const [current, workspace] = await Promise.all(["current", "workspace"].map(key => new Promise((ok, fail) => {
        const get = store.get(key); get.onsuccess = () => ok(get.result); get.onerror = () => fail(get.error);
      })));
      return {current, workspace, diagnostics:{text:document.getElementById("loading-status")?.textContent,dataset:document.getElementById("loading-status")?.dataset}};
    } finally { db.close(); }
  });
}
const empty = JSON.stringify({format:"rysmo",version:2,length_unit:"m",display_units:"m"});
const boxWithInsetTopFace = JSON.stringify({
  format:"rysmo", version:2, length_unit:"m", display_units:"m",
  camera:{target:[0.5,0.5,0.5],distance:4,yaw:-0.9,pitch:0.8,fov_y:0.6108652381980153,parallel:false,eye_base_z:0},
  vertices:[
    [1,0,0,0],[2,1,0,0],[3,1,1,0],[4,0,1,0],
    [5,0,0,1],[6,1,0,1],[7,1,1,1],[8,0,1,1],
    [9,0.25,0.25,1],[10,0.75,0.25,1],[11,0.75,0.75,1],[12,0.25,0.75,1],
  ].map(([id,x,y,z])=>({id,p:[x,y,z]})),
  edges:[
    [21,1,2],[22,2,3],[23,3,4],[24,4,1],
    [25,5,6],[26,6,7],[27,7,8],[28,8,5],
    [29,1,5],[30,2,6],[31,3,7],[32,4,8],
    [33,9,10],[34,10,11],[35,11,12],[36,12,9],
  ].map(([id,a,b])=>({id,v:[a,b]})),
  faces:[
    {id:41,outer:[1,4,3,2]},
    {id:42,outer:[5,6,7,8],holes:[[9,12,11,10]]},
    {id:43,outer:[9,10,11,12]},
    {id:44,outer:[1,2,6,5]},
    {id:45,outer:[2,3,7,6]},
    {id:46,outer:[3,4,8,7]},
    {id:47,outer:[4,1,5,8]},
  ],
});
const followMeFixture = JSON.stringify({
  format:"rysmo", version:2, length_unit:"m", display_units:"m",
  camera:{target:[1.5,0,0.15],distance:6,yaw:2.4,pitch:0.6,fov_y:0.6108652381980153,parallel:false,eye_base_z:0},
  vertices:[
    {id:1,p:[0,-0.2,0]},{id:2,p:[0,-0.2,0.3]},{id:3,p:[0,0.2,0.3]},
    {id:4,p:[0,0.2,0]},{id:5,p:[0,0.5,0]},{id:6,p:[3,0.5,0]},
  ],
  edges:[
    {id:11,v:[1,2]},{id:12,v:[2,3]},{id:13,v:[3,4]},
    {id:14,v:[4,1]},{id:15,v:[5,6]},
  ],
  faces:[{id:21,outer:[1,2,3,4]}],
});
const boxWithReversedFace = JSON.stringify({
  format:"rysmo", version:2, length_unit:"m", display_units:"m",
  camera:{target:[0.5,0.5,0.5],distance:4,yaw:-0.9,pitch:0.8,fov_y:0.6108652381980153,parallel:false,eye_base_z:0},
  vertices:[
    [1,0,0,0],[2,1,0,0],[3,1,1,0],[4,0,1,0],
    [5,0,0,1],[6,1,0,1],[7,1,1,1],[8,0,1,1],
  ].map(([id,x,y,z])=>({id,p:[x,y,z]})),
  edges:[
    [11,1,2],[12,2,3],[13,3,4],[14,4,1],
    [15,5,6],[16,6,7],[17,7,8],[18,8,5],
    [19,1,5],[20,2,6],[21,3,7],[22,4,8],
  ].map(([id,a,b])=>({id,v:[a,b]})),
  faces:[
    {id:31,outer:[1,4,3,2]},
    {id:32,outer:[5,6,7,8]},
    {id:33,outer:[1,2,6,5]},
    {id:34,outer:[2,6,7,3]},
    {id:35,outer:[3,4,8,7]},
    {id:36,outer:[4,1,5,8]},
  ],
});
const boxSelectionFixture = JSON.stringify({
  format:"rysmo", version:2, length_unit:"m", display_units:"m",
  camera:{target:[0,0,0],distance:10,yaw:-Math.PI/2,pitch:Math.PI/2,fov_y:0.6108652381980153,parallel:true,eye_base_z:0},
  vertices:[
    {id:1,p:[-1,0,0]},{id:2,p:[1,0,0]},
    {id:3,p:[-3,1,0]},{id:4,p:[3,1,0]},
  ],
  edges:[{id:11,v:[1,2]},{id:12,v:[3,4]}],
});
const selectionModifierFixture = JSON.stringify({
  format:"rysmo", version:2, length_unit:"m", display_units:"m",
  camera:{target:[0,0,0],distance:10,yaw:-Math.PI/2,pitch:Math.PI/2,fov_y:0.6108652381980153,parallel:true,eye_base_z:0},
  vertices:[
    {id:1,p:[-1,-1,0]},{id:2,p:[1,-1,0]},
    {id:3,p:[-3,1,0]},{id:4,p:[3,1,0]},
  ],
  edges:[{id:11,v:[1,2]},{id:12,v:[3,4]}],
});
const splitPlaneFixture = JSON.stringify({
  format:"rysmo", version:2, length_unit:"m", display_units:"m",
  camera:{target:[0,0,0],distance:10,yaw:-Math.PI/2,pitch:Math.PI/2,fov_y:0.6108652381980153,parallel:true,eye_base_z:0},
  vertices:[
    {id:1,p:[-1,-1,0]},{id:2,p:[1,-1,0]},
    {id:3,p:[1,1,0]},{id:4,p:[-1,1,0]},
  ],
  edges:[
    {id:11,v:[1,2]},{id:12,v:[2,3]},{id:13,v:[3,4]},{id:14,v:[4,1]},{id:15,v:[1,3]},
  ],
  faces:[{id:21,outer:[1,2,3]},{id:22,outer:[1,3,4]}],
});

test("demo boots and saves a valid model", {timeout:180000}, async t => {
  const page = await editor(t);
  const canvas = await page.locator("#rysmo-canvas").boundingBox();
  assert.equal(canvas.width, 1280);
  assert.equal(canvas.height, 800);
  await state(page, /triangles/);
  const saved = await save(page);
  assert.equal(saved.format, "rysmo");
  assert.ok(saved.faces.length > 0);
});

test("command search activates every editor tool without changing the model", {timeout:300000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  const original = await save(page);
  const tools = [
    "Select", "Eraser", "Line", "Freehand", "Arc", "Three Point Arc", "Center Arc", "Pie",
    "Rectangle", "Rotated Rectangle", "Circle", "Polygon", "Push/Pull", "Offset", "Follow Me",
    "Move", "Rotate", "Scale", "Tape Measure", "Protractor", "Axes", "Paint Bucket", "Orbit",
    "Pan", "Zoom", "Zoom Window", "Position Camera", "Look Around", "Dimensions", "Text", "Walk",
  ];
  for (const tool of tools) {
    await searchCommand(page, tool);
    await page.waitForFunction(name => document.getElementById("loading-status")?.dataset.tool === name, tool, {timeout:30000});
    await settleFrame(page);
  }
  assert.deepEqual(await save(page), original, "changing tools through command search must not edit the document");
});

test("command search makes a group and Undo/Redo restore its document transaction", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, splitPlaneFixture, "command-search-group.rysmo");
  const original = await save(page);
  await page.mouse.move(700, 400);
  await page.keyboard.press("Control+a");
  await searchCommand(page, "Make Group");
  await state(page, /dirty":"true/);
  const grouped = await save(page);
  assert.equal(grouped.definitions.length, 1);
  assert.equal(grouped.instances.length, 1);

  await searchCommand(page, "Undo");
  assert.deepEqual(await save(page), original, "Undo from command search must restore the exact input document");

  await searchCommand(page, "Redo");
  await state(page, /dirty":"true/);
  assert.deepEqual(await save(page), grouped, "Redo from command search must restore the exact grouped document");
});

for (const mode of ["textured", "shaded", "monochrome", "hidden_line", "wireframe", "x_ray"]) {
  test(`Face Style ${mode} renders and persists on the same model`, {timeout:180000}, async t => {
    const page = await editor(t);
    const document = JSON.parse(boxWithInsetTopFace);
    document.style = {faces:mode, edges:true, profiles:true, xray_opacity:0.35};
    document.materials = [
      {id:1000, name:"Warm paint", color:[0.92, 0.18, 0.08, 1]},
      {id:1001, name:"Cool paint", color:[0.08, 0.52, 0.86, 1]},
    ];
    document.faces.forEach((face, index) => { face.material = 1000 + index % 2; });
    const filename = `display-style-${mode}.rysmo`;
    await open(page, JSON.stringify(document), filename);
    await state(page, /ready · .* triangles/);
    await settleFrame(page);
    await page.waitForTimeout(300);

    const saved = await save(page);
    assert.equal(saved.style.faces, mode, `the active document must preserve the ${mode} face style`);
    assert.equal(saved.style.edges, true);
    assert.equal(saved.style.profiles, true);
    assert.equal(saved.style.xray_opacity, 0.35);
    await page.locator("#rysmo-canvas").screenshot({path:resolve(artifacts, `display-style-${mode}.png`)});
  });
}

test("viewport context menu opens and exposes model actions", {timeout:420000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.click(620, 440, {button:"right"});
  await page.waitForFunction(() => document.getElementById("loading-status")?.dataset.contextMenu === "open", undefined, {timeout:30000});
  await settleFrame(page);
  await page.screenshot({path:resolve(artifacts, "viewport-context-menu-open.png")});
  // The first context action is Zoom Extents; it should dismiss the popup and
  // leave the empty model valid and editable.
  await page.mouse.click(710, 498);
  await page.waitForFunction(() => document.getElementById("loading-status")?.dataset.contextMenu === "closed", undefined, {timeout:30000});
  await page.locator("#rysmo-canvas").focus();
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
  const before = await save(page);
  assert.equal(before.faces.length, 0);
  assert.equal(before.edges.length, 0);
  assert.equal(before.vertices.length, 0);
});

test("browser diagnostics expose live frames, WASM memory and a profile download", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.waitForFunction(() => {
    const text = document.getElementById("web-diagnostics")?.textContent || "";
    return text.includes("Browser frames:") && text.includes("WASM memory:") && text.includes("Canvas:");
  }, undefined, {timeout:30000});
  await page.evaluate(() => {
    window.__rysmoEditorUpdates = 0;
    new MutationObserver(records => {
      window.__rysmoEditorUpdates += records.filter(record => record.attributeName === "data-editor-updated").length;
    }).observe(document.getElementById("web-diagnostics"), {attributes:true});
  });
  await page.waitForTimeout(2200); // Let the renderer settle before measuring idle UI wakeups.
  await page.evaluate(() => { window.__rysmoEditorUpdates = 0; });
  await page.waitForTimeout(3200);
  const idleUpdates = await page.evaluate(() => window.__rysmoEditorUpdates);
  assert.ok(idleUpdates <= 5, `Idle editor should update about once per second; observed ${idleUpdates} updates in 3.2 seconds`);
  await page.evaluate(() => { window.__rysmoIdleUpdateBaseline = window.__rysmoEditorUpdates; });
  await page.mouse.move(620, 420);
  await page.waitForFunction(() => window.__rysmoEditorUpdates > window.__rysmoIdleUpdateBaseline, undefined, {timeout:750});
  await page.evaluate(() => {
    window.__rysmoDiagnosticBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob && blob.type === "application/json") window.__rysmoDiagnosticBlob = blob;
      return createObjectURL(blob);
    };
  });
  const pending = page.waitForEvent("download", {timeout:30000});
  await page.getByRole("button", {name:"Download profile"}).click();
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "rysmo-profile.json");
  const profile = await page.evaluate(async () => JSON.parse(await window.__rysmoDiagnosticBlob.text()));
  assert.ok(profile.wasmBytes > 0);
  assert.ok(["BrowserWebGpu", "Gl"].includes(profile.rendererBackend), `Unexpected renderer backend: ${profile.rendererBackend}`);
  assert.ok(profile.milestones.some(sample => sample.stage === "model_installed"));
  assert.ok(profile.samples.some(sample => sample.stage === "editor_update"));
  assert.match(profile.editor, /History: undo \d+ \/ redo/);
  const build = JSON.parse(await readFile(resolve(dist, "build-report.json"), "utf8"));
  await writeFile(resolve(artifacts, "idle-repaint.json"), JSON.stringify({
    idle_window_ms:3200,
    idle_editor_updates:idleUpdates,
    idle_limit_updates:5,
    interaction_repaint_within_ms:750,
    wasm_allocated_bytes:profile.wasmBytes,
    renderer_backend:profile.rendererBackend,
    wasm_sha256:build.wasm_sha256,
  }, null, 2) + "\n");
});

test("Settings applies and undoes renderer quality presets", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  const original = await save(page);
  await click(page, 1212, 108);
  await page.waitForTimeout(200);
  await page.keyboard.type("Settings");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(200);
  await click(page, 414, 363);
  await state(page, /dirty":"true/);
  const performance = await save(page);
  assert.equal(performance.style.lighting, "flat");
  assert.equal(performance.style.shadows, false);
  assert.equal(performance.style.render_scale, 0.75);
  assert.equal(performance.style.texture_limit, 1024);
  assert.equal(performance.style.texture_anisotropy, 1);
  assert.equal(performance.style.anti_aliasing, "off");

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).style, original.style);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).style, performance.style);
});

test("F1 opens searchable editor help without editing the model", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  const original = await save(page);
  await page.keyboard.press("F1");
  await page.waitForTimeout(300);
  await page.screenshot({path:resolve(artifacts, "help-current-tool.png")});
  const canvasBounds = await page.evaluate(() => {
    const canvas = document.querySelector("#rysmo-canvas");
    return canvas?.getBoundingClientRect().toJSON();
  });
  assert.ok(canvasBounds?.width >= 1280);
  await click(page, 423, 201);
  await page.keyboard.type("Rotated Rectangle");
  await page.waitForTimeout(250);
  await page.screenshot({path:resolve(artifacts, "help-search-rotated-rectangle.png")});
  assert.deepEqual(await save(page), original);
});

test("opt-in browser screen reader speaks focused interface labels", {timeout:180000}, async t => {
  const page = await editor(t, "empty&diagnostics&screenreader-test");
  await page.evaluate(() => {
    const preferences = JSON.parse(localStorage.getItem("rysmo.preferences.v1") || "{}");
    preferences.screen_reader = true;
    localStorage.setItem("rysmo.preferences.v1", JSON.stringify(preferences));
  });
  await page.reload();
  await page.waitForFunction(() => document.getElementById("loading-status")?.dataset.tool);
  await page.locator("#rysmo-canvas").focus();
  await state(page, /ready · .* triangles/);
  await page.keyboard.press("Tab");
  await page.waitForFunction(() => window.__rysmoSpoken?.length > 0, undefined, {timeout:10000});
  const spoken = await page.evaluate(() => window.__rysmoSpoken);
  assert.ok(spoken.some(text => text.trim().length > 0), "focused editor labels should produce browser speech");
});

test("Atmosphere is unavailable in eframe WebGL renderer", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await click(page, 1212, 108);
  await page.keyboard.type("Settings");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  await click(page, 601, 363);
  await page.keyboard.press("Escape");
  await page.locator("#rysmo-canvas").focus();
  const sunStyle = (await save(page)).style;
  assert.equal(sunStyle.lighting, "sun");
  assert.equal(sunStyle.tone_mapping, "ag_x");
  assert.equal(sunStyle.atmosphere, false);
  await page.screenshot({path:resolve(artifacts, "atmosphere-webgl-disabled-control.png")});
  const nativeAtmosphereProject = await save(page);
  nativeAtmosphereProject.style.atmosphere = true;
  await open(page, JSON.stringify(nativeAtmosphereProject), "native-atmosphere.rysmo");
  const preservedAtmosphere = (await save(page)).style;
  assert.equal(preservedAtmosphere.atmosphere, true);
  assert.equal(preservedAtmosphere.lighting, "sun");
  await click(page, 1006, 201);
  await page.waitForTimeout(1000);
  await page.screenshot({path:resolve(artifacts, "atmosphere-webgl-project.png")});
});

test("Web renderer exposes advanced image quality and preserves native quality settings", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await click(page, 1212, 108);
  await page.keyboard.type("Settings");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(250);
  await click(page, 397, 264);
  await page.waitForTimeout(200);
  await click(page, 516, 363);
  await page.mouse.move(650, 625);
  await page.mouse.wheel(0, 560);
  await page.waitForTimeout(200);
  await page.screenshot({path:resolve(artifacts, "renderer-quality-webgl-controls.png")});

  // Settings are painted into the WebGL canvas, so exercise the visible
  // controls and verify their effect through the normal project save path.
  await click(page, 386, 411);
  await click(page, 386, 442);
  await click(page, 386, 478);
  await click(page, 386, 508);
  await click(page, 386, 550);
  const balanced = await save(page);
  assert.equal(balanced.style.anti_aliasing, "fxaa");
  assert.equal(balanced.style.ambient_occlusion, true);
  assert.equal(balanced.style.cavity, true);
  assert.equal(balanced.style.contact_shadows, true);
  assert.equal(balanced.style.screen_space_reflections, true);
  await page.keyboard.press("Escape");
  await page.locator("#rysmo-canvas").focus();
  const style = await save(page);
  style.style.anti_aliasing = "msaa4";
  style.style.ambient_occlusion = true;
  await open(page, JSON.stringify(style), "web-quality-fallback.rysmo");
  const preserved = await save(page);
  assert.equal(preserved.style.anti_aliasing, "msaa4");
  assert.equal(preserved.style.ambient_occlusion, true);
  assert.equal(preserved.style.cavity, true);
  assert.equal(preserved.style.contact_shadows, true);
  assert.equal(preserved.style.screen_space_reflections, true);
  await click(page, 1212, 108);
  await page.keyboard.type("Settings");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(200);
  await click(page, 397, 264);
  await page.mouse.move(650, 625);
  await page.mouse.wheel(0, 560);
  await page.waitForTimeout(200);
  await page.screenshot({path:resolve(artifacts, "renderer-quality-webgl-msaa-fallback.png")});
});

test("Appearance settings preserve topology edge display through undo", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, boxWithReversedFace);
  const original = await save(page);
  await click(page, 1212, 108);
  await page.waitForTimeout(500);
  await page.keyboard.type("Settings");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(500);
  await page.mouse.move(850, 640);
  await page.mouse.wheel(0, 520);
  await page.waitForTimeout(300);
  await page.mouse.move(850, 640);
  await page.mouse.wheel(0, 360);
  await page.waitForTimeout(300);
  await click(page, 412, 638);
  await page.mouse.move(850, 640);
  await page.mouse.wheel(0, 360);
  await page.waitForTimeout(300);
  await page.screenshot({path:resolve(artifacts, "topology-edges-settings-open.png")});
  await click(page, 386, 440);
  await state(page, /dirty":"true/);
  const noEdges = await save(page);
  assert.equal(noEdges.style.edges, false);
  assert.equal(noEdges.faces.length, 6);
  assert.equal(noEdges.edges.length, 12);
  await click(page, 1006, 201);
  await page.screenshot({path:resolve(artifacts, "topology-edges-hidden.png")});
  await historyShortcut(page, "Control+z");
  const restored = await save(page);
  assert.equal(restored.style?.edges ?? true, original.style?.edges ?? true);
  assert.equal(restored.edges.length, 12);
  await page.screenshot({path:resolve(artifacts, "topology-edges-restored.png")});
});

test("Inspector visibility persists across a browser reload", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.locator("#rysmo-canvas").focus();
  await click(page, 1212, 108);
  await page.waitForTimeout(200);
  await page.screenshot({path:resolve(artifacts, "inspector-search-open.png")});
  await page.keyboard.type("Inspector");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => {
    const saved = JSON.parse(localStorage.getItem("rysmo.preferences.v1") || "{}");
    return saved.remember_layout && saved.inspector;
  }, undefined, {timeout:10000});

  await page.reload();
  await page.waitForFunction(() => {
    const e = document.getElementById("loading-status");
    return e?.dataset.model && e?.dataset.tool;
  }, undefined, {timeout:120000});
  await page.locator("#rysmo-canvas").focus();
  await page.waitForTimeout(250);
  const preferences = await page.evaluate(() => JSON.parse(localStorage.getItem("rysmo.preferences.v1") || "{}"));
  assert.equal(preferences.remember_layout, true);
  assert.equal(preferences.inspector, true);
  await page.screenshot({path:resolve(artifacts, "inspector-restored.png")});
});

test("First touch activates and remembers the tablet workspace", {timeout:180000}, async t => {
  const page = await editor(t, "demo&diagnostics", {hasTouch:true});
  await page.touchscreen.tap(600, 400);
  await page.waitForFunction(() => {
    const saved = JSON.parse(localStorage.getItem("rysmo.preferences.v1") || "{}");
    return saved.touch === true;
  }, undefined, {timeout:10000});
  await page.screenshot({path:resolve(artifacts, "tablet-workspace-first-touch.png")});

  await page.reload();
  await page.waitForFunction(() => {
    const e = document.getElementById("loading-status");
    return e?.dataset.model && e?.dataset.tool;
  }, undefined, {timeout:120000});
  await page.locator("#rysmo-canvas").focus();
  const preferences = await page.evaluate(() => JSON.parse(localStorage.getItem("rysmo.preferences.v1") || "{}"));
  assert.equal(preferences.touch, true);
  await page.waitForTimeout(250);
  await page.screenshot({path:resolve(artifacts, "tablet-workspace-restored.png")});
});

test("second touch on tablet UI cancels viewport pinch navigation", {timeout:180000}, async t => {
  const page = await editor(t, "demo&diagnostics", {hasTouch:true});
  await page.touchscreen.tap(600, 400);
  await page.waitForFunction(() => JSON.parse(localStorage.getItem("rysmo.preferences.v1") || "{}").touch === true);
  await page.waitForTimeout(100);

  const cdp = await page.context().newCDPSession(page);
  const dispatch = (type, touchPoints) => cdp.send("Input.dispatchTouchEvent", {type, touchPoints});
  const initialCamera = await cameraState(page);
  const first = {id:1, x:600, y:450, radiusX:4, radiusY:4, force:1};
  const rotated = {...first, x:660};
  await dispatch("touchStart", [first]);
  await dispatch("touchMove", [rotated]);
  await page.waitForFunction(yaw => Math.abs(Number(document.getElementById("loading-status")?.dataset.cameraYaw) - yaw) > 0.02,
    initialCamera.yaw, {timeout:10000});

  const beforePanelTouch = await cameraState(page);
  const secondOnHeader = {id:2, x:600, y:20, radiusX:4, radiusY:4, force:1};
  await dispatch("touchStart", [rotated, secondOnHeader]);
  await dispatch("touchMove", [rotated, {...secondOnHeader, x:720}]);
  await page.waitForTimeout(250);
  const afterPanelTouch = await cameraState(page);

  assert.ok(Math.abs(afterPanelTouch.yaw - beforePanelTouch.yaw) < 1e-6,
    "a touch that starts on the tablet header must stop the active orbit");
  assert.ok(Math.abs(afterPanelTouch.distance - beforePanelTouch.distance) < 1e-6,
    "a touch that starts on the tablet header must not start a pinch zoom");
  await dispatch("touchEnd", []);
});

test("open draw undo redo save and reopen preserve actual geometry", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.waitForFunction(() => document.getElementById("rysmo-canvas")?.getAttribute("alt") === "browser-test.rysmo - Rysmo");
  assert.equal(await page.locator("#rysmo-canvas").getAttribute("aria-label"), "browser-test.rysmo - Rysmo");
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.waitForFunction(() => document.getElementById("rysmo-canvas")?.getAttribute("alt") === "browser-test.rysmo* - Rysmo");
  assert.equal(await page.locator("#rysmo-canvas").getAttribute("alt"), "browser-test.rysmo* - Rysmo");
  await page.keyboard.press("Escape");
  await historyShortcut(page, "Control+z");
  await state(page, /ready · 0 triangles/);
  await page.waitForFunction(() => document.getElementById("rysmo-canvas")?.getAttribute("alt") === "browser-test.rysmo - Rysmo");
  assert.equal(await page.locator("#rysmo-canvas").getAttribute("alt"), "browser-test.rysmo - Rysmo");
  await historyShortcut(page, "Control+Shift+z");
  await state(page, /dirty":"true/);
  await page.waitForFunction(() => document.getElementById("rysmo-canvas")?.getAttribute("alt") === "browser-test.rysmo* - Rysmo");
  assert.equal(await page.locator("#rysmo-canvas").getAttribute("aria-label"), "browser-test.rysmo* - Rysmo");
  const saved = await save(page);
  await state(page, /dirty":"false/);
  await page.waitForFunction(() => document.getElementById("rysmo-canvas")?.getAttribute("alt") === "browser-test.rysmo - Rysmo");
  assert.equal(await page.locator("#rysmo-canvas").getAttribute("alt"), "browser-test.rysmo - Rysmo");
  assert.equal(saved.faces.length, 1);
  assert.equal(saved.edges.length, 4);
  assert.equal(saved.vertices.length, 4);
  const vertices = new Map(saved.vertices.map(vertex => [vertex.id, vertex.p]));
  const lengths = saved.edges.map(edge => {
    const a = vertices.get(edge.v[0]), b = vertices.get(edge.v[1]);
    return Math.hypot(...a.map((value, index) => value - b[index]));
  }).sort((a,b)=>a-b);
  for (const [index, expected] of [1,1,2,2].entries()) assert.ok(Math.abs(lengths[index] - expected) < 1e-6);
  await open(page, JSON.stringify(saved), "roundtrip.rysmo");
  await state(page, /ready · [1-9][0-9]* triangles/);
  await page.waitForFunction(() => document.getElementById("rysmo-canvas")?.getAttribute("alt") === "roundtrip.rysmo - Rysmo");
  assert.equal(await page.locator("#rysmo-canvas").getAttribute("alt"), "roundtrip.rysmo - Rysmo");
  const reopened = await save(page);
  for (const part of ["vertices","edges","faces"]) assert.deepEqual(reopened[part], saved[part]);
});

test("New document preserves the prior model in a separate tab", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty, "first-model.rysmo");
  await page.mouse.move(620, 440);
  await page.keyboard.press("l");
  await state(page, /tool":"Line/);
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const first = await save(page);
  assert.equal(first.edges.length, 1);

  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("New");
  await page.keyboard.press("Enter");
  await page.locator("#rysmo-canvas").focus();
  await click(page, 1100, 700);
  await state(page, /ready · 0 triangles/);
  const second = await save(page);
  assert.equal(second.edges.length, 0);
  assert.equal(second.faces.length, 0);

  await click(page, 174, 62);
  const restored = await save(page);
  assert.deepEqual(restored.edges, first.edges);
  assert.deepEqual(restored.vertices, first.vertices);
});

test("Make Component moves selected geometry into a reusable definition", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, splitPlaneFixture, "component-source.rysmo");
  const original = await save(page);
  assert.equal(original.faces.length, 2);
  assert.equal(original.edges.length, 5);

  await page.mouse.move(700, 400);
  await page.keyboard.press("Control+a");
  await page.keyboard.press("g");
  await state(page, /dirty":"true/);
  const component = await save(page);
  assert.equal(component.definitions.length, 1);
  assert.equal(component.instances.length, 1);
  assert.equal(component.faces.length, original.faces.length);
  assert.equal(component.edges.length, original.edges.length);
  assert.equal(component.vertices.length, original.vertices.length);
  assert.ok(component.faces.every(face => face.in === component.definitions[0].id));
  assert.ok(component.edges.every(edge => edge.in === component.definitions[0].id));
  assert.ok(component.vertices.every(vertex => vertex.in === component.definitions[0].id));

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.definitions.length, 0);
  assert.equal(undone.instances.length, 0);
  assert.deepEqual(undone.faces, original.faces);
  assert.deepEqual(undone.edges, original.edges);
  assert.deepEqual(undone.vertices, original.vertices);
});

test("From Scratch creates an editable terrain grid in one undo step", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await click(page, 1212, 108);
  await page.waitForTimeout(200);
  await page.keyboard.type("From Scratch");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Move"/);
  await page.locator("#rysmo-canvas").focus();

  await click(page, 620, 440);
  await page.keyboard.type("2", {delay:80});
  await page.keyboard.press("Enter");
  await settleFrame(page);
  await page.keyboard.type("1", {delay:80});
  await page.keyboard.press("Enter");
  await settleFrame(page);
  await state(page, /dirty":"true/);

  const terrain = await save(page);
  assert.equal(terrain.definitions.length, 1);
  assert.equal(terrain.instances.length, 1);
  assert.equal(terrain.faces.length, 2);
  assert.equal(terrain.edges.length, 5);
  assert.equal(terrain.vertices.length, 4);
  assert.ok(terrain.faces.every(face => face.in === terrain.definitions[0].id));
  const points = terrain.vertices.filter(vertex => vertex.in === terrain.definitions[0].id).map(vertex => vertex.p);
  const extents = [0, 1, 2].map(axis => Math.max(...points.map(point => point[axis])) - Math.min(...points.map(point => point[axis])));
  assert.ok(Math.abs(extents[0] - 2) < 1e-8, `terrain length is ${extents[0]}`);
  assert.ok(Math.abs(extents[1] - 1) < 1e-8, `terrain width is ${extents[1]}`);

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.faces.length, 0);
  assert.equal(undone.instances.length, 0);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.equal(redone.faces.length, 2);
  assert.equal(redone.edges.length, 5);
});

test("Outliner hides and shows an instance and offers rename", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, splitPlaneFixture, "outliner-source.rysmo");
  await page.mouse.move(700, 400);
  await page.keyboard.press("Control+a");
  await page.keyboard.press("g");
  await state(page, /dirty":"true/);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Inspector");
  await page.keyboard.press("Enter");
  await page.locator("#rysmo-canvas").focus();
  await click(page, 1100, 700);
  await click(page, 990, 243);
  await click(page, 1132, 645);
  const hidden = await save(page);
  assert.equal(hidden.instances.length, 1);
  assert.equal(hidden.instances[0].hidden, true);

  await click(page, 1192, 645);
  const shown = await save(page);
  assert.notEqual(shown.instances[0].hidden, true);

  await page.mouse.click(1040, 645, {button:"right"});
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
  await click(page, 1078, 670);
  await page.keyboard.press("Control+a");
  await page.keyboard.type("Renamed Part");
  await click(page, 393, 481);
  await state(page, /dirty":"true/);
  const renamed = await save(page);
  assert.equal(renamed.instances.length, 1);
  assert.equal(renamed.instances[0].name, "Renamed Part");
});

test("Dimensions creates an associated edge measurement and remains undoable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, splitPlaneFixture, "dimension-source.rysmo");
  const original = await save(page);
  await click(page, 583, 107);
  await state(page, /tool":"Dimensions/);
  await click(page, 589, 347);
  await page.waitForTimeout(150);
  await click(page, 785, 347);
  await page.waitForTimeout(150);
  await page.keyboard.type("0.5", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  const measured = await save(page);
  assert.equal(measured.dimensions.length, 1);
  assert.equal(measured.dimensions[0].measure.kind, "linear");
  const {from,to}=measured.dimensions[0].measure;
  assert.ok(Math.abs(Math.hypot(...to.point.map((x,i)=>x-from.point[i]))-2)<1e-6, JSON.stringify(measured.dimensions[0].measure));
  assert.ok(Math.abs(Math.hypot(...measured.dimensions[0].offset)-0.5)<1e-6);
  assert.ok(from.reference && to.reference);
  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).dimensions, original.dimensions);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).dimensions, measured.dimensions);
});

test("Dimensions creates an associated diameter from a circular edge", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(640, 450);
  await page.keyboard.press("c");
  await state(page, /tool":"Circle/);
  await click(page, 640, 450);
  await page.mouse.move(720, 450, {steps:6});
  await click(page, 720, 450);
  const circle = await save(page);
  assert.equal(circle.curves.length, 1);
  assert.equal(circle.curves[0].kind, "circle");

  await click(page, 583, 107);
  await state(page, /tool":"Dimensions/);
  await click(page, 719, 432);
  await page.keyboard.type("0.5", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  const measured = await save(page);
  assert.equal(measured.dimensions.length, 1);
  const dimension = measured.dimensions[0];
  assert.equal(dimension.measure.kind, "radial");
  assert.equal(dimension.measure.diameter, true);
  assert.ok(Math.abs(dimension.measure.reference.radius - circle.curves[0].radius) < 1e-6);
  assert.ok(dimension.measure.reference.curve != null);
  assert.ok(Math.abs(Math.hypot(...dimension.offset) - 0.5) < 1e-6);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.deepEqual(undone.dimensions, circle.dimensions, JSON.stringify(await page.locator("#loading-status").evaluate(el => ({dataset:el.dataset,active:document.activeElement?.id || document.activeElement?.tagName,keys:window.__rysmoKeyTrace}))));
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).dimensions, measured.dimensions);
});

test("Text creates screen annotations and remains undoable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  const original = await save(page);
  await click(page, 619, 107);
  await state(page, /tool":"Text/);
  await click(page, 1100, 700);
  await page.waitForTimeout(150);
  await page.keyboard.type("Rysmo note");
  await click(page, 588, 506);
  await state(page, /dirty":"true/);
  const annotated = await save(page);
  assert.equal(annotated.texts.length, 1);
  assert.equal(annotated.texts[0].content, "Rysmo note");
  assert.equal(annotated.texts[0].placement.kind, "screen");
  assert.ok(annotated.texts[0].placement.position.every(value => value >= 0 && value <= 1));

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).texts, original.texts);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).texts, annotated.texts);
});

test("3D Text creates editable geometry and remains undoable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  const original = await save(page);
  await page.keyboard.press("Shift+s");
  await settleFrame(page);
  await page.keyboard.type("3D Text");
  await page.keyboard.press("Enter");
  await settleFrame(page);
  await page.waitForTimeout(250);
  await page.screenshot({path:resolve(root, "docs/verification/eframe-web-3d-text-dialog-2026-12-03.png")});
  await page.keyboard.type("Rysmo");
  await click(page, 858, 646);
  await settleFrame(page);
  await click(page, 640, 450);
  await state(page, /dirty":"true/);
  const created = await save(page);
  assert.equal(created.instances.length, original.instances.length + 1);
  assert.ok(created.vertices.length > original.vertices.length);
  assert.ok(created.edges.length > original.edges.length);
  assert.ok(created.faces.length > original.faces.length);
  await page.mouse.move(900, 700);
  await settleFrame(page);
  await page.screenshot({path:resolve(root, "docs/verification/eframe-web-3d-text-created-2026-12-03.png")});

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.deepEqual(undone.vertices, original.vertices);
  assert.deepEqual(undone.edges, original.edges);
  assert.deepEqual(undone.faces, original.faces);
  assert.deepEqual(undone.instances, original.instances);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.deepEqual(redone.vertices, created.vertices);
  assert.deepEqual(redone.edges, created.edges);
  assert.deepEqual(redone.faces, created.faces);
  assert.deepEqual(redone.instances, created.instances);
});

test("Text attaches a leader annotation to a face and remains undoable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");

  const original = await save(page);
  await click(page, 619, 107);
  await state(page, /tool":"Text/);
  await drag(page, 720, 500, 860, 420);
  await page.waitForTimeout(150);
  await page.keyboard.type("Face note");
  await click(page, 588, 506);
  await state(page, /dirty":"true/);
  const annotated = await save(page);
  assert.equal(annotated.texts.length, 1);
  assert.equal(annotated.texts[0].content, "Face note");
  assert.equal(annotated.texts[0].placement.kind, "attached");
  assert.equal(annotated.texts[0].placement.anchor.reference.kind, "face");
  assert.ok(annotated.texts[0].placement.leader.kind !== "none");

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).texts, original.texts);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).texts, annotated.texts);
});

test("Text double-click creates an area label attached to a face", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const original = await save(page);

  await click(page, 619, 107);
  await state(page, /tool":"Text/);
  await page.mouse.dblclick(720, 500, {delay:80});
  await page.waitForTimeout(150);
  await click(page, 588, 506);
  await state(page, /dirty":"true/);
  const annotated = await save(page);
  assert.equal(annotated.texts.length, 1);
  assert.equal(annotated.texts[0].content, "2.000 m²");
  assert.equal(annotated.texts[0].placement.kind, "attached");
  assert.equal(annotated.texts[0].placement.anchor.reference.kind, "face");
  assert.equal(annotated.texts[0].placement.leader.kind, "none");

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).texts, original.texts);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).texts, annotated.texts);
});

test("PushPull turns a drawn rectangle into a closed box", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  await page.keyboard.press("p");
  await state(page, /tool":"Push\/Pull/);
  await page.mouse.move(720, 500);
  await click(page, 720, 500);
  await page.mouse.move(720, 450, {steps:8});
  await page.keyboard.type("1", {delay:80});
  await page.keyboard.press("Enter");
  // The document is already dirty from Rectangle, so wait for the renderer's
  // topology count to confirm PushPull committed before sending Escape.
  await page.waitForFunction(() => /undo 2\b/.test(document.getElementById("web-diagnostics")?.dataset.editor || ""), undefined, {timeout:30000});
  await page.keyboard.press("Escape");

  const box = await save(page);
  assert.equal(box.faces.length, 6);
  assert.equal(box.edges.length, 12);
  assert.equal(box.vertices.length, 8);
  await historyShortcut(page, "Control+z");
  assert.equal((await save(page)).faces.length, 1, JSON.stringify(await page.locator("#loading-status").evaluate(el => ({dataset:el.dataset,active:document.activeElement?.id || document.activeElement?.tagName,keys:window.__rysmoKeyTrace}))));
  await historyShortcut(page, "Control+Shift+z");
  assert.equal((await save(page)).faces.length, 6);
});

test("PushPull through a face cuts a hole through a closed solid", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, boxWithInsetTopFace, "push-through.rysmo");
  await state(page, /ready · [1-9][0-9]* triangles/);
  const starting = await save(page);
  assert.equal(starting.faces.length, 7);
  assert.equal(starting.edges.length, 16);
  assert.equal(starting.vertices.length, 12);
  await page.mouse.move(687, 355);
  await page.keyboard.press("p");
  await state(page, /tool":"Push\/Pull/);
  await click(page, 687, 355);
  await page.keyboard.type("-1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);

  const cut = await save(page);
  assert.equal(cut.faces.length, 10);
  assert.equal(cut.edges.length, 24);
  assert.equal(cut.vertices.length, 16);
  assert.ok(cut.faces.filter(face => face.holes?.length).length >= 2, "both ends of the through-hole have a boundary loop");

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.faces.length, 7, JSON.stringify(await page.locator("#loading-status").evaluate(el => ({dataset:el.dataset,active:document.activeElement?.id || document.activeElement?.tagName,keys:window.__rysmoKeyTrace}))));
  assert.equal(undone.edges.length, 16);
  assert.equal(undone.vertices.length, 12);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.equal(redone.faces.length, 10);
  assert.ok(redone.faces.filter(face => face.holes?.length).length >= 2);
});

test("Follow Me sweeps a selected profile along an edge path", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, followMeFixture, "follow-me.rysmo");
  const original = await save(page);
  assert.equal(original.faces.length, 1);
  assert.equal(original.edges.length, 5);
  assert.equal(original.vertices.length, 6);

  // The saved oblique camera faces the profile and places the path at (624,500)
  // and its centre at (886,569) in this 1280×800 browser viewport.
  await page.mouse.move(624, 500);
  await page.keyboard.press("Space");
  await click(page, 624, 500);
  await click(page, 1213, 107);
  // The egui command search is painted into the canvas, not exposed as a DOM input.
  await page.waitForTimeout(200);
  await page.keyboard.type("Follow Me");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Follow Me/);
  await page.mouse.move(886, 569, {steps:4});
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
  await click(page, 886, 569);
  await page.waitForTimeout(250);
  const afterClick = await page.locator("#loading-status").evaluate(el => ({text:el.textContent,model:el.dataset.model,dirty:el.dataset.dirty,tool:el.dataset.tool}));
  assert.equal(afterClick.dirty, "true", JSON.stringify(afterClick));

  const swept = await save(page);
  assert.equal(swept.faces.length, 6);
  assert.ok(swept.edges.length > original.edges.length);
  assert.ok(swept.vertices.length > original.vertices.length);
  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).faces, original.faces);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).faces, swept.faces);
});

test("Offset expands a face outline and remains undoable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");

  await page.mouse.move(720, 500);
  await page.keyboard.press("f");
  await state(page, /tool":"Offset/);
  await click(page, 720, 500);
  await page.mouse.move(850, 500, {steps:8});
  await settleFrame(page);
  await page.keyboard.type("0.25", {delay:80});
  await page.keyboard.press("Enter");
  // The rectangle already made the document dirty, so the dirty flag cannot
  // prove that Enter's Offset edit has reached the next eframe update.
  await settleFrame(page);
  await state(page, /dirty":"true/);

  const offset = await save(page);
  assert.equal(offset.faces.length, 2);
  assert.equal(offset.edges.length, 8);
  assert.equal(offset.vertices.length, 8);
  const bounds = offset.vertices.reduce((b, vertex) => vertex.p.reduce((acc, value, axis) => {
    acc.min[axis] = Math.min(acc.min[axis], value);
    acc.max[axis] = Math.max(acc.max[axis], value);
    return acc;
  }, b), {min:[Infinity,Infinity,Infinity], max:[-Infinity,-Infinity,-Infinity]});
  assert.ok(bounds.max[0] - bounds.min[0] > 2, `outward offset expands the rectangle width: ${JSON.stringify(bounds)}`);
  assert.ok(bounds.max[1] - bounds.min[1] > 1, `outward offset expands the rectangle height: ${JSON.stringify(bounds)}`);

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.faces.length, 1, JSON.stringify(await page.locator("#loading-status").evaluate(el => ({dataset:el.dataset,active:document.activeElement?.id || document.activeElement?.tagName,keys:window.__rysmoKeyTrace}))));
  assert.equal(undone.edges.length, 4);
  assert.equal(undone.vertices.length, 4);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.equal(redone.faces.length, 2);
  assert.equal(redone.edges.length, 8);
  assert.equal(redone.vertices.length, 8);
});

test("Offset duplicates a preselected edge chain", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 500);
  await page.keyboard.press("l");
  await state(page, /tool":"Line/);
  await click(page, 620, 500);
  await click(page, 820, 500);
  await page.keyboard.press("Escape");
  await state(page, /dirty":"true/);

  await page.keyboard.press("Control+a");
  await page.keyboard.press("f");
  await state(page, /tool":"Offset/);
  await click(page, 720, 500);
  await page.mouse.move(720, 550, {steps:8});
  await settleFrame(page);
  await page.keyboard.type("0.25", {delay:80});
  await page.keyboard.press("Enter");
  await settleFrame(page);
  await state(page, /dirty":"true/);

  const offset = await save(page);
  assert.equal(offset.faces.length, 0);
  assert.equal(offset.edges.length, 2);
  assert.equal(offset.vertices.length, 4);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.edges.length, 1, JSON.stringify(await page.locator("#loading-status").evaluate(el => ({dataset:el.dataset,active:document.activeElement?.id || document.activeElement?.tagName,keys:window.__rysmoKeyTrace}))));
  assert.equal(undone.vertices.length, 2);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.equal(redone.edges.length, 2);
  assert.equal(redone.vertices.length, 4);
});

test("Move translates the selected geometry by an exact distance", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const original = await save(page);

  await page.keyboard.press("Control+a");
  await page.keyboard.press("m");
  await state(page, /tool":"Move/);
  await click(page, 720, 500);
  await page.mouse.move(820, 500, {steps:8});
  await settleFrame(page);
  await page.keyboard.type("0.5", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  const moved = await save(page);
  assert.equal(moved.faces.length, original.faces.length);
  assert.equal(moved.edges.length, original.edges.length);
  assert.equal(moved.vertices.length, original.vertices.length);
  const initialVertices = new Map(original.vertices.map(vertex => [vertex.id, vertex.p]));
  const shifts = moved.vertices.map(vertex => vertex.p.map((value, axis) => value - initialVertices.get(vertex.id)[axis]));
  for (const shift of shifts.slice(1)) assert.ok(shift.every((value, axis) => Math.abs(value - shifts[0][axis]) < 1e-6));
  assert.ok(Math.abs(Math.hypot(...shifts[0]) - 0.5) < 1e-5, `move distance is ${Math.hypot(...shifts[0])}`);

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.deepEqual(undone.vertices, original.vertices);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.deepEqual(redone.vertices, moved.vertices);
});

test("Rotate turns selected geometry by an exact angle", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const original = await save(page);

  await page.keyboard.press("Control+a");
  await page.keyboard.press("q");
  await state(page, /tool":"Rotate/);
  await click(page, 720, 500);
  await click(page, 820, 500);
  await page.keyboard.type("90", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  const rotated = await save(page);
  assert.equal(rotated.faces.length, original.faces.length);
  assert.equal(rotated.edges.length, original.edges.length);
  assert.equal(rotated.vertices.length, original.vertices.length);
  const extent = vertices => vertices.reduce((b, vertex) => vertex.p.reduce((acc, value, axis) => {
    acc.min[axis] = Math.min(acc.min[axis], value);
    acc.max[axis] = Math.max(acc.max[axis], value);
    return acc;
  }, b), {min:[Infinity,Infinity,Infinity], max:[-Infinity,-Infinity,-Infinity]}).max
    .map((value, axis) => value - vertices.reduce((min, vertex) => Math.min(min, vertex.p[axis]), Infinity));
  const before = extent(original.vertices), after = extent(rotated.vertices);
  assert.ok(Math.abs(before[0] - 2) < 1e-6 && Math.abs(before[1] - 1) < 1e-6);
  assert.ok(Math.abs(after[0] - 1) < 1e-5, `rotated width is ${after[0]}`);
  assert.ok(Math.abs(after[1] - 2) < 1e-5, `rotated height is ${after[1]}`);

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.deepEqual(undone.vertices, original.vertices);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.deepEqual(redone.vertices, rotated.vertices);
});

test("Scale doubles the selected rectangle dimensions", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const original = await save(page);

  await page.keyboard.press("Control+a");
  await page.keyboard.press("s");
  await state(page, /tool":"Scale/);
  await click(page, 802, 485);
  await page.keyboard.type("2", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  const scaled = await save(page);
  assert.equal(scaled.faces.length, original.faces.length);
  assert.equal(scaled.edges.length, original.edges.length);
  assert.equal(scaled.vertices.length, original.vertices.length);
  const bounds = vertices => {
    const min = [Infinity,Infinity,Infinity], max = [-Infinity,-Infinity,-Infinity];
    for (const vertex of vertices) for (let axis = 0; axis < 3; axis++) {
      min[axis] = Math.min(min[axis], vertex.p[axis]);
      max[axis] = Math.max(max[axis], vertex.p[axis]);
    }
    return max.map((value, axis) => value - min[axis]);
  };
  const before = bounds(original.vertices), after = bounds(scaled.vertices);
  assert.ok(Math.abs(before[0] - 2) < 1e-6 && Math.abs(before[1] - 1) < 1e-6);
  assert.ok(Math.abs(after[0] - 4) < 1e-5, `scaled width is ${after[0]}`);
  assert.ok(Math.abs(after[1] - 2) < 1e-5, `scaled height is ${after[1]}`);

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).vertices, original.vertices);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).vertices, scaled.vertices);
});

test("Eraser removes a picked edge and remains undoable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("l");
  await state(page, /tool":"Line/);
  await click(page, 620, 440);
  await click(page, 820, 560);
  await page.keyboard.press("Escape");
  await state(page, /dirty":"true/);
  const original = await save(page);
  assert.equal(original.edges.length, 1);
  assert.equal(original.vertices.length, 2);

  await page.mouse.move(720, 500);
  await page.keyboard.press("e");
  await state(page, /tool":"Eraser/);
  await click(page, 720, 500);
  await state(page, /dirty":"true/);
  const erased = await save(page);
  assert.equal(erased.faces.length, 0);
  assert.equal(erased.edges.length, 0);
  assert.equal(erased.vertices.length, 0);

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).edges, original.edges);
  await historyShortcut(page, "Control+Shift+z");
  assert.equal((await save(page)).edges.length, 0);
});

test("Viewport face selection targets Delete and is undoable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const original = await save(page);
  assert.equal(original.faces.length, 1);

  await page.mouse.move(720, 500);
  await page.keyboard.press("Space");
  await state(page, /tool":"Select/);
  await click(page, 720, 500);
  await page.keyboard.press("Delete");
  await state(page, /dirty":"true/);
  const deleted = await save(page);
  assert.equal(deleted.faces.length, 0);
  assert.equal(deleted.edges.length, original.edges.length);

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).faces, original.faces);
  await historyShortcut(page, "Control+Shift+z");
  assert.equal((await save(page)).faces.length, 0);
});

test("Line inference snaps clicks near existing endpoints", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const original = await save(page);
  assert.equal(original.faces.length, 1);
  assert.equal(original.edges.length, 4);
  assert.equal(original.vertices.length, 4);

  await page.mouse.move(620, 440);
  await page.keyboard.press("l");
  await state(page, /tool":"Line/);
  await click(page, 624, 437);
  await click(page, 762, 536);
  await state(page, /dirty":"true/);
  await page.screenshot({path:resolve(root, "docs/verification/eframe-web-inference-snap-2026-12-03.png")});
  const snapped = await save(page);
  assert.equal(snapped.vertices.length, original.vertices.length,
    `endpoint inference should reuse existing vertices instead of creating near-duplicates; original=${JSON.stringify(original.vertices)} snapped=${JSON.stringify(snapped.vertices)}`);
  assert.equal(snapped.edges.length, original.edges.length + 1);
  assert.equal(snapped.faces.length, original.faces.length + 1);

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).vertices, original.vertices);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).vertices, snapped.vertices);
});

test("Window and crossing selection follow drag direction", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, boxSelectionFixture, "selection-window.rysmo");
  const original = await save(page);
  assert.equal(original.edges.length, 2);
  assert.equal(original.vertices.length, 4);

  await page.mouse.move(650, 400);
  await page.keyboard.press("Space");
  await state(page, /tool":"Select/);
  await drag(page, 570, 320, 800, 480);
  await page.keyboard.press("Delete");
  await state(page, /dirty":"true/);
  const windowDeleted = await save(page);
  assert.equal(windowDeleted.edges.length, 1);
  assert.deepEqual(windowDeleted.vertices.map(vertex => vertex.p[1]), [1, 1]);

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).edges, original.edges);
  await click(page, 1050, 550);
  await drag(page, 800, 320, 570, 480);
  await page.keyboard.press("Delete");
  await state(page, /dirty":"true/);
  const crossingDeleted = await save(page);
  assert.equal(crossingDeleted.edges.length, 0);
  assert.equal(crossingDeleted.vertices.length, 0);
  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).edges, original.edges);
});

test("Selection modifier clicks add, toggle and remove geometry", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, selectionModifierFixture, "selection-modifiers.rysmo");
  const original = await save(page);
  assert.equal(original.edges.length, 2);

  await page.mouse.move(650, 400);
  await page.keyboard.press("Space");
  await state(page, /tool":"Select/);
  await click(page, 720, 545);
  await page.keyboard.down("Control");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await click(page, 720, 347);
  await page.keyboard.up("Control");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await page.keyboard.press("Delete");
  await state(page, /dirty":"true/);
  await editorState(page, /Model: 0 faces \/ 0 edges/);
  assert.equal((await save(page)).edges.length, 0);

  await historyShortcut(page, "Control+z");
  await editorState(page, /Model: 0 faces \/ 2 edges/);
  assert.deepEqual((await save(page)).edges, original.edges);
  await click(page, 720, 545);
  await page.keyboard.down("Shift");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await click(page, 720, 347);
  await page.keyboard.up("Shift");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await page.keyboard.press("Delete");
  await state(page, /dirty":"true/);
  await editorState(page, /Model: 0 faces \/ 0 edges/);
  const toggled = await save(page);
  assert.equal(toggled.edges.length, 0);

  await historyShortcut(page, "Control+z");
  await editorState(page, /Model: 0 faces \/ 2 edges/);
  assert.deepEqual((await save(page)).edges, original.edges);
  await click(page, 720, 545);
  await page.keyboard.down("Control");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await click(page, 720, 347);
  await page.keyboard.up("Control");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await page.keyboard.down("Control");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await page.keyboard.down("Shift");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await click(page, 720, 545);
  await page.keyboard.up("Shift");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await page.keyboard.up("Control");
  await page.waitForTimeout(80);
  await settleFrame(page);
  await page.keyboard.press("Delete");
  await state(page, /dirty":"true/);
  await editorState(page, /Model: 0 faces \/ 1 edges/);
  const removed = await save(page);
  assert.equal(removed.edges.length, 1);
  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).edges, original.edges);
});

test("Double-click selects a connected surface and its boundary", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, splitPlaneFixture, "split-plane.rysmo");
  const original = await save(page);
  assert.equal(original.faces.length, 2);
  assert.equal(original.edges.length, 5);

  await page.mouse.move(700, 400);
  await page.keyboard.press("Space");
  await state(page, /tool":"Select/);
  await page.mouse.dblclick(687, 446, {delay:80});
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
  await page.keyboard.press("Delete");
  await state(page, /dirty":"true/);
  const deleted = await save(page);
  assert.equal(deleted.faces.length, 0);
  assert.equal(deleted.edges.length, 4);
  assert.deepEqual(deleted.edges.map(edge => edge.id), [11,12,13,14]);

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).faces, original.faces);
});

test("Reverse Faces flips the selected face winding without changing topology", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const original = await save(page);

  await page.mouse.move(720, 500);
  await page.keyboard.press("Space");
  await state(page, /tool":"Select/);
  await click(page, 720, 500);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Reverse Faces");
  await page.keyboard.press("Enter");
  await page.locator("#rysmo-canvas").focus();
  await click(page, 1100, 700);
  await state(page, /dirty":"true/);

  const reversed = await save(page);
  assert.equal(reversed.faces.length, original.faces.length);
  assert.deepEqual(reversed.edges, original.edges);
  assert.deepEqual(reversed.vertices, original.vertices);
  const winding = (doc, face) => {
    const points = new Map(doc.vertices.map(vertex => [vertex.id, vertex.p]));
    return face.outer.reduce((sum, id, index) => {
      const a = points.get(id), b = points.get(face.outer[(index + 1) % face.outer.length]);
      return sum + a[0] * b[1] - b[0] * a[1];
    }, 0);
  };
  assert.ok(winding(original, original.faces[0]) < 0);
  assert.ok(winding(reversed, reversed.faces[0]) > 0);

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).faces, original.faces);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).faces, reversed.faces);
});

test("Orient Faces repairs a closed shell from a reference face", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, boxWithReversedFace, "reversed-shell.rysmo");
  const original = await save(page);
  assert.equal(original.faces.length, 6);
  assert.equal(original.edges.length, 12);
  assert.equal(original.vertices.length, 8);
  const orientedEdgePairs = faces => {
    const uses = new Map();
    for (const face of faces) for (const loop of [face.outer,...(face.holes || [])]) {
      for (let i=0;i<loop.length;i++) {
        const a=loop[i], b=loop[(i+1)%loop.length], key=`${Math.min(a,b)}:${Math.max(a,b)}`;
        uses.set(key,[...(uses.get(key) || []),a < b ? 1 : -1]);
      }
    }
    return [...uses.values()];
  };
  assert.ok(orientedEdgePairs(original.faces).some(pair => pair.length !== 2 || pair[0] === pair[1]));

  await page.mouse.move(687, 351);
  await page.keyboard.press("Space");
  await state(page, /tool":"Select/);
  await click(page, 687, 351);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Orient Faces");
  await page.keyboard.press("Enter");
  await page.locator("#rysmo-canvas").focus();
  await click(page, 1100, 700);
  await state(page, /dirty":"true/);

  const repaired = await save(page);
  assert.equal(repaired.faces.length, original.faces.length);
  assert.deepEqual(repaired.edges, original.edges);
  assert.deepEqual(repaired.vertices, original.vertices);
  assert.ok(orientedEdgePairs(repaired.faces).every(pair => pair.length === 2 && pair[0] !== pair[1]));
  const reference = repaired.faces.find(face => face.id === 32);
  assert.deepEqual(reference.outer, original.faces.find(face => face.id === 32).outer);

  await historyShortcut(page, "Control+z");
  assert.deepEqual((await save(page)).faces, original.faces);
  await historyShortcut(page, "Control+Shift+z");
  assert.deepEqual((await save(page)).faces, repaired.faces);
});

test("Circle keeps its analytic curve and segment count through undo and redo", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(640, 450);
  await page.keyboard.press("c");
  await state(page, /tool":"Circle/);
  await click(page, 640, 450);
  await page.mouse.move(720, 450, {steps:6});
  await click(page, 720, 450);
  await state(page, /dirty":"true/);

  const circle = await save(page);
  assert.equal(circle.faces.length, 1);
  assert.equal(circle.edges.length, 24);
  assert.equal(circle.vertices.length, 24);
  assert.equal(circle.curves.length, 1);
  assert.equal(circle.curves[0].kind, "circle");
  assert.equal(circle.curves[0].segments, 24);

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.faces.length, 0);
  assert.equal(undone.curves.length, 0);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.equal(redone.curves[0].kind, "circle");
  assert.equal(redone.curves[0].segments, 24);
});

test("Freehand drag persists an editable polyline and undoes in one step", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Freehand");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Freehand/);
  await drag(page, 600, 450, 800, 530);
  await state(page, /dirty":"true/);

  const stroke = await save(page);
  assert.equal(stroke.faces.length, 0);
  assert.ok(stroke.edges.length > 1, "drag samples should produce a useful polyline");
  assert.equal(stroke.curves.length, 1);
  assert.equal(stroke.curves[0].kind, "polyline");
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.edges.length, 0);
  assert.equal(undone.curves.length, 0);
});

test("Polygon creates a closed analytic profile with its configured segments", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Polygon");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Polygon/);
  await click(page, 620, 440);
  await click(page, 740, 500);
  await state(page, /dirty":"true/);

  const polygon = await save(page);
  assert.equal(polygon.faces.length, 1);
  assert.equal(polygon.curves.length, 1);
  assert.equal(polygon.curves[0].kind, "polygon");
  assert.ok(polygon.curves[0].segments >= 3);
  assert.equal(polygon.edges.length, polygon.curves[0].segments);
  assert.equal(polygon.vertices.length, polygon.curves[0].segments);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.faces.length, 0);
  assert.equal(undone.curves.length, 0);
});

test("Rotated Rectangle creates one planar four-edge face", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Rotated Rectangle");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Rotated Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 600, 440);
  await click(page, 790, 445);
  await click(page, 600, 600);
  await state(page, /dirty":"true/);

  const rectangle = await save(page);
  assert.equal(rectangle.faces.length, 1);
  assert.equal(rectangle.edges.length, 4);
  assert.equal(rectangle.vertices.length, 4);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.faces.length, 0);
  assert.equal(undone.edges.length, 0);
});

test("Three Point Arc retains its analytic sweep through browser input", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Three Point Arc");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Three Point Arc/);
  await page.keyboard.press("ArrowUp");
  await click(page, 600, 500);
  await click(page, 700, 420);
  await click(page, 800, 500);
  await state(page, /dirty":"true/);

  const arc = await save(page);
  assert.equal(arc.faces.length, 0);
  assert.equal(arc.curves.length, 1);
  assert.equal(arc.curves[0].kind, "arc");
  assert.ok(Math.abs(arc.curves[0].sweep) > 0);
  assert.ok(arc.edges.length >= 2);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.curves.length, 0);
});

test("Tape Measure creates a construction guide without model edges", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await page.keyboard.press("t");
  await state(page, /tool":"Tape Measure/);
  await click(page, 600, 440);
  await click(page, 780, 500);
  await state(page, /dirty":"true/);

  const measured = await save(page);
  assert.equal(measured.faces.length, 0);
  assert.equal(measured.edges.length, 0);
  assert.equal(measured.guides.length, 1);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.guides.length, 0);
});

test("Axes tool updates the drawing frame and Undo restores the prior axes", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Axes");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Axes/);
  await click(page, 600, 440);
  await click(page, 780, 440);
  await click(page, 640, 550);
  await state(page, /dirty":"true/);

  const reoriented = await save(page);
  const axes = reoriented.axes;
  assert.ok(axes.origin.some(value => Math.abs(value) > 1e-4), `origin should move: ${JSON.stringify(axes)}`);
  assert.ok(Math.abs(axes.x.reduce((sum, value, i) => sum + value * axes.y[i], 0)) < 1e-5);
  assert.ok(Math.abs(Math.hypot(...axes.x) - 1) < 1e-5);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  const restored = undone.axes || {origin:[0, 0, 0], x:[1, 0, 0], y:[0, 1, 0]};
  assert.deepEqual(restored.origin, [0, 0, 0]);
  assert.deepEqual(restored.x, [1, 0, 0]);
  assert.deepEqual(restored.y, [0, 1, 0]);
});

test("Protractor can commit an angled guide from its three point workflow", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Protractor");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Protractor/);
  await page.keyboard.press("ArrowUp");
  await click(page, 600, 500);
  await click(page, 700, 500);
  await page.mouse.move(700, 400, {steps:5});
  await page.keyboard.down("Control");
  await click(page, 700, 400);
  await page.keyboard.up("Control");
  await state(page, /dirty":"true/);

  const measured = await save(page);
  assert.equal(measured.faces.length, 0);
  assert.equal(measured.edges.length, 0);
  assert.equal(measured.guides.length, 1);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.guides.length, 0);
});

test("Center Arc creates a curved edge with an editable sweep", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Center Arc");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Center Arc/);
  await page.keyboard.press("ArrowUp");
  await click(page, 600, 500);
  await click(page, 700, 500);
  await page.mouse.move(600, 400, {steps:5});
  await click(page, 600, 400);
  await state(page, /dirty":"true/);

  const arc = await save(page);
  assert.equal(arc.faces.length, 0);
  assert.equal(arc.curves.length, 1);
  assert.equal(arc.curves[0].kind, "arc");
  assert.ok(Math.abs(arc.curves[0].sweep) > 0);
  assert.ok(arc.edges.length >= 2);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.curves.length, 0);
  assert.equal(undone.edges.length, 0);
});

test("Pie creates an analytic sector face and undoes as one operation", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Pie");
  await page.keyboard.press("Enter");
  await state(page, /tool":"Pie/);
  await page.keyboard.press("ArrowUp");
  await click(page, 600, 500);
  await click(page, 700, 500);
  await page.mouse.move(600, 400, {steps:5});
  await click(page, 600, 400);
  await state(page, /dirty":"true/);

  const pie = await save(page);
  assert.equal(pie.faces.length, 1);
  assert.equal(pie.curves.length, 1);
  assert.equal(pie.curves[0].kind, "arc");
  assert.ok(pie.edges.length >= 3);
  assert.ok(pie.vertices.length >= 3);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.faces.length, 0);
  assert.equal(undone.curves.length, 0);
});

test("Arc keeps its analytic sweep through interactive placement and undo/redo", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(500, 450);
  await page.keyboard.press("a");
  await state(page, /tool":"Arc/);
  await click(page, 500, 450);
  await click(page, 650, 450);
  await page.mouse.move(575, 430, {steps:6});
  await click(page, 575, 430);
  await state(page, /dirty":"true/);

  const arc = await save(page);
  assert.equal(arc.faces.length, 0);
  assert.equal(arc.curves.length, 1);
  assert.equal(arc.curves[0].kind, "arc");
  assert.equal(arc.curves[0].segments, 12);
  assert.ok(arc.curves[0].radius > 0);
  assert.ok(Math.abs(arc.curves[0].sweep) > 10 && Math.abs(arc.curves[0].sweep) < 180, `arc sweep is ${arc.curves[0].sweep}`);
  assert.equal(arc.edges.length, 12);
  assert.equal(arc.vertices.length, 13);

  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.curves.length, 0);
  assert.equal(undone.edges.length, 0);
  await historyShortcut(page, "Control+Shift+z");
  const redone = await save(page);
  assert.equal(redone.curves[0].kind, "arc");
  assert.equal(redone.curves[0].segments, 12);
});

test("viewport orbit and zoom are saved and restored with the document", {timeout:180000}, async t => {
  const page = await editor(t, "demo&diagnostics", {viewport:{width:1280,height:705},deviceScaleFactor:1});
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  const initial = await save(page);
  assert.ok(initial.camera, "saved documents include their camera");

  await page.mouse.move(640, 420);
  await page.mouse.down({button:"middle"});
  await page.mouse.move(760, 475, {steps:8});
  await page.mouse.up({button:"middle"});
  await page.mouse.wheel(0, -180);
  await page.waitForTimeout(300);

  const moved = await save(page);
  assert.notDeepEqual(moved.camera, initial.camera, "orbit and wheel input change the saved camera");
  await open(page, JSON.stringify(moved), "camera-roundtrip.rysmo");
  await state(page, /ready · 0 triangles/);
  const reopened = await save(page);
  assert.deepEqual(reopened.camera, moved.camera, "opening the file restores the saved camera");
  await writeFile(resolve(artifacts, "camera-orbit-result.json"), JSON.stringify({initial:initial.camera, moved:moved.camera, reopened:reopened.camera}, null, 2));
});

test("Camera menu toggles parallel projection and stores the camera mode", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  const initial = await save(page);
  assert.equal(initial.camera.parallel, false);

  await click(page, 220, 22);
  await page.waitForTimeout(100);
  await click(page, 260, 270);
  const parallel = await save(page);
  assert.equal(parallel.camera.parallel, true);

  await click(page, 220, 22);
  await click(page, 270, 307);
  await click(page, 500, 306);
  const top = await save(page);
  assert.equal(top.camera.parallel, true);
  assert.ok(Math.abs(top.camera.yaw + Math.PI / 2) < 1e-8);
  assert.ok(Math.abs(top.camera.pitch - Math.PI / 2) < 1e-8);
  await open(page, JSON.stringify(top), "top-camera.rysmo");
  const reopened = await save(page);
  assert.deepEqual(reopened.camera, top.camera, "opening the file restores the standard parallel view");
});

test("Camera tools position, look, walk, pan and zoom the viewport", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  const initial = await save(page);

  await click(page, 210, 108);
  await state(page, /tool":"Position Camera/);
  await page.mouse.move(578, 556);
  await page.waitForTimeout(250);
  await page.screenshot({path:resolve(artifacts, "camera-position-preview.png")});
  await click(page, 578, 556);
  await state(page, /tool":"Look Around/);
  const positioned = await save(page);
  assert.notDeepEqual(positioned.camera, initial.camera, "Position Camera moves the saved eye");

  await click(page, 246, 108);
  await state(page, /tool":"Look Around/);
  await drag(page, 600, 400, 690, 445);
  const looked = await save(page);
  assert.notDeepEqual(looked.camera, positioned.camera, "Look Around turns the camera in place");

  await click(page, 282, 108);
  await state(page, /tool":"Walk/);
  await drag(page, 600, 400, 650, 435);
  const walked = await save(page);
  assert.notDeepEqual(walked.camera, looked.camera, "Walk moves the eye through the scene");

  await click(page, 66, 108);
  await state(page, /tool":"Pan/);
  await drag(page, 600, 400, 670, 430);
  const panned = await save(page);
  assert.notDeepEqual(panned.camera, walked.camera, "Pan changes the view target");

  await click(page, 138, 108);
  await state(page, /tool":"Zoom Window/);
  await drag(page, 350, 260, 900, 620);
  const zoomed = await save(page);
  assert.notDeepEqual(zoomed.camera, panned.camera, "Zoom Window changes the saved camera framing");
});

test("Scenes restore their saved camera view", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  const original = await save(page);

  await click(page, 1212, 108);
  await page.waitForTimeout(100);
  await page.keyboard.type("Scenes");
  await page.keyboard.press("Enter");
  await click(page, 1065, 243);
  await state(page, /dirty":"true/);
  const withScene = await save(page);
  assert.equal(withScene.scenes.length, 1);
  assertCameraNear(withScene.scenes[0].camera, original.camera, "the scene captures the current document camera");

  await click(page, 1212, 108);
  await page.waitForTimeout(100);
  await page.keyboard.type("Settings");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(150);
  await click(page, 352, 384);
  await state(page, /dirty":"true/);
  const changedStyle = await save(page);
  assert.equal(changedStyle.style.lighting, "sun", "the Balanced preset changes the saved scene's lighting");
  await click(page, 842, 222);

  await page.mouse.move(500, 420);
  await page.mouse.down({button:"middle"});
  await page.mouse.move(620, 480, {steps:8});
  await page.mouse.up({button:"middle"});
  await page.waitForTimeout(200);
  const changed = await save(page);
  assert.notDeepEqual(changed.camera, withScene.scenes[0].camera, "orbiting moves away from the saved scene camera");

  await click(page, 45, 154);
  await page.waitForTimeout(200);
  const restored = await save(page);
  assertCameraNear(restored.camera, withScene.scenes[0].camera, "restoring the scene returns to its saved camera");
  assert.equal(restored.style?.lighting ?? "flat", withScene.scenes[0].style.lighting, "restoring the scene returns to its saved style");
});

test("copy and paste duplicate geometry and remain undoable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await state(page, /tool":"Rectangle/);
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Control+c");
  await page.keyboard.press("Control+v");
  await click(page, 920, 500);
  await state(page, /dirty":"true/);
  const pasted = await save(page);
  assert.equal(pasted.faces.length, 2);
  assert.equal(pasted.edges.length, 8);
  assert.equal(pasted.vertices.length, 8);
  await historyShortcut(page, "Control+z");
  const undone = await save(page);
  assert.equal(undone.faces.length, 1);
  assert.equal(undone.edges.length, 4);
});

test("Paint Bucket assigns an in-model material and Undo restores the face", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  const source = await save(page);
  assert.equal(source.faces.length, 1);

  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Materials");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  await click(page, 1068, 362);
  await page.keyboard.press("b");
  await state(page, /tool":"Paint Bucket/);
  const withMaterial = await save(page);
  assert.equal(withMaterial.materials.length, 1);
  assert.equal(withMaterial.faces[0].material ?? null, null);

  await click(page, 520, 485);
  await state(page, /dirty":"true/);
  const painted = await save(page);
  assert.equal(painted.materials.length, 1);
  assert.equal(painted.faces.length, 1);
  assert.ok(
    painted.faces[0].material === painted.materials[0].id || painted.faces[0].back_material === painted.materials[0].id,
    `the bucket assigns the selected visible side: ${JSON.stringify({face:painted.faces[0], material:painted.materials[0]})}`
  );

  await historyShortcut(page, "Control+z");
  const unpainted = await save(page);
  assert.equal(unpainted.materials.length, 1);
  assert.equal(unpainted.faces[0].material ?? null, null);
  assert.equal(unpainted.faces[0].back_material ?? null, null);
});

test("PNG texture import, positioning, painting and Undo remain editable", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");

  const image = await readFile(resolve(root, "crates/rysmo_app/brand/icon-32.png"));
  await page.evaluate(base64 => { window.__rysmoNextImage = {name:"texture.png", base64}; }, image.toString("base64"));
  await click(page, 1213, 107);
  await page.waitForTimeout(200);
  await page.keyboard.type("Materials");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  await click(page, 1070, 400);
  await state(page, /tool":"Paint Bucket/);
  let doc = await save(page);
  const texturedMaterial = doc.materials.find(material => material.texture);
  assert.ok(texturedMaterial, "PNG import creates a textured material");

  await click(page, 520, 485);
  await state(page, /dirty":"true/);
  doc = await save(page);
  assert.ok(
    doc.faces[0].material === texturedMaterial.id || doc.faces[0].back_material === texturedMaterial.id,
    "the painted face references the imported textured material"
  );
  await writeFile(resolve(root, "target/eframe-web-textured-face.rysmo"), JSON.stringify(doc));
  await page.keyboard.press("Space");
  await state(page, /tool":"Select/);
  await click(page, 520, 485);
  await page.locator("#rysmo-canvas").focus();
  await page.keyboard.press("Shift+s");
  await settleFrame(page);
  await page.keyboard.type("Position Texture");
  await page.keyboard.press("Enter");
  await settleFrame(page);
  await page.screenshot({path:resolve(root, "docs/verification/eframe-web-texture-position-2026-12-03.png")});
  await drag(page, 520, 485, 545, 500);
  await page.keyboard.press("Enter");
  await settleFrame(page);
  doc = await save(page);
  assert.ok(doc.faces[0].uv?.pins, "Texture Position stores perspective pins after a viewport drag");
  await page.mouse.move(900, 700);
  await settleFrame(page);
  await page.screenshot({path:resolve(root, "docs/verification/eframe-web-textured-face-2026-12-03.png")});
  await historyShortcut(page, "Control+z");
  doc = await save(page);
  assert.equal(doc.faces[0].uv ?? null, null, "Undo restores the default texture projection");
  assert.equal(doc.faces[0].back_material, texturedMaterial.id, "Undo restores the original texture placement and keeps paint");
});

test("canceling the beforeunload warning keeps a dirty model open", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("l");
  await state(page, /tool":"Line/);
  await click(page, 620, 440);
  await click(page, 820, 520);
  await page.keyboard.press("Escape");
  await state(page, /dirty":"true/);

  const originalUrl = page.url();
  const navigation = page.goto(`${base}/?diagnostics`, {timeout:120000}).catch(() => null);
  const dialog = await page.waitForEvent("dialog", {timeout:30000});
  assert.equal(dialog.type(), "beforeunload");
  await dialog.dismiss();
  await navigation;
  assert.equal(page.url(), originalUrl);
  await state(page, /dirty":"true/);
  const saved = await save(page);
  assert.equal(saved.edges.length, 1);
});

test("OBJ import worker opens a new document with geometry", {timeout:180000}, async t => {
  const page = await editor(t);
  const chooser = page.waitForEvent("filechooser");
  await click(page, 52, 21);
  await click(page, 100, 208);
  await click(page, 430, 208);
  await (await chooser).setFiles({
    name:"browser-triangle.obj",
    mimeType:"text/plain",
    buffer:Buffer.from("o Triangle\nv 0 0 0\nv 2 0 0\nv 0 1 0\nf 1 2 3\n")
  });
  await page.waitForTimeout(600);
  await page.mouse.move(700, 600);
  await page.mouse.wheel(0, 500);
  await page.waitForTimeout(200);
  await click(page, 575, 567);
  // The host updates the visible workspace message, while its diagnostic DOM
  // reports only the renderer state and cannot expose that canvas status text.
  await page.waitForTimeout(500);
  const imported = await save(page);
  assert.equal(imported.faces.length, 1);
  assert.equal(imported.edges.length, 3);
  assert.equal(imported.vertices.length, 3);
});

test("DXF import worker opens editable linework in a new document", {timeout:180000}, async t => {
  const page = await editor(t);
  const chooser = page.waitForEvent("filechooser");
  await click(page, 52, 21);
  await click(page, 100, 208);
  await click(page, 430, 208);
  await (await chooser).setFiles({
    name:"browser-lines.dxf",
    mimeType:"application/dxf",
    buffer:Buffer.from(`0
SECTION
2
HEADER
9
$INSUNITS
70
6
0
ENDSEC
0
SECTION
2
ENTITIES
0
LINE
8
Walls
10
0
20
0
11
2
21
0
0
LINE
8
Walls
10
2
20
0
11
2
21
1
0
ENDSEC
0
EOF
`)
  });
  await page.waitForTimeout(600);
  await page.mouse.move(700, 600);
  await page.mouse.wheel(0, 500);
  await page.waitForTimeout(200);
  await click(page, 575, 567);
  await page.waitForTimeout(500);
  const imported = await save(page);
  assert.equal(imported.edges.length, 2);
  assert.equal(imported.faces.length, 0);
  assert.equal(imported.vertices.length, 3);
  assert.equal(imported.tags.length, 1);
});

test("GLB import worker opens editable mesh geometry in a new document", {timeout:180000}, async t => {
  const page = await editor(t);
  const chooser = page.waitForEvent("filechooser");
  await click(page, 52, 21);
  await click(page, 100, 208);
  await click(page, 430, 208);
  await (await chooser).setFiles({
    name:"browser-triangle.glb",
    mimeType:"model/gltf-binary",
    buffer:triangleGlb()
  });
  await page.waitForTimeout(600);
  await page.mouse.move(700, 600);
  await page.mouse.wheel(0, 500);
  await page.waitForTimeout(200);
  await click(page, 575, 567);
  await page.waitForTimeout(500);
  const imported = await save(page);
  assert.equal(imported.faces.length, 1);
  assert.equal(imported.edges.length, 3);
  assert.equal(imported.vertices.length, 3);
});

test("OBJ import can be placed into the current document and undone", {timeout:180000}, async t => {
  const page = await editor(t);
  const chooser = page.waitForEvent("filechooser");
  await click(page, 52, 21);
  await click(page, 100, 208);
  await click(page, 430, 208);
  await (await chooser).setFiles({
    name:"placed-triangle.obj",
    mimeType:"text/plain",
    buffer:Buffer.from("o Triangle\nv 0 0 0\nv 2 0 0\nv 0 1 0\nf 1 2 3\n")
  });
  await page.waitForTimeout(600);
  await page.mouse.move(700, 600);
  await page.mouse.wheel(0, 500);
  await page.waitForTimeout(200);
  await click(page, 550, 525);
  await click(page, 700, 520);
  await page.waitForTimeout(300);
  const placed = await save(page);
  assert.equal(placed.faces.length, 38);
  assert.equal(placed.edges.length, 99);
  assert.equal(placed.vertices.length, 67);
  assert.equal(placed.definitions.length, 2);
  assert.equal(placed.instances.length, 4);
  await historyShortcut(page, "Control+z");
  await state(page, /dirty":"true/);
  const undone = await save(page);
  assert.equal(undone.faces.length, 37);
  assert.equal(undone.edges.length, 96);
  assert.equal(undone.vertices.length, 64);
  assert.equal(undone.definitions.length, 1);
  assert.equal(undone.instances.length, 3);
});

test("OBJ export downloads geometry that the browser importer can reopen", {timeout:180000}, async t => {
  const page = await editor(t);
  await page.evaluate(() => {
    window.__rysmoExportBlobs = [];
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoExportBlobs.push(blob);
      return createObjectURL(blob);
    };
  });
  const downloaded = [];
  page.on("download", file => downloaded.push(file.suggestedFilename()));
  await click(page, 1212, 68);
  await page.keyboard.type("Export OBJ");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => window.__rysmoExportBlobs.length >= 2, undefined, {timeout:30000});
  await page.waitForFunction(() => window.__rysmoExportBlobs.length >= 2 && document.querySelectorAll("a[download]").length === 0);
  const [obj, mtl] = await page.evaluate(async () => Promise.all(window.__rysmoExportBlobs.slice(0, 2).map(blob => blob.text())));
  assert.match(obj, /^mtllib Untitled\.mtl/m);
  assert.match(mtl, /newmtl /);
  assert.match(obj, /^v /m);
  const exportedFaces = (obj.match(/^f /gm) || []).length;
  assert.ok(exportedFaces > 0);
  assert.ok(downloaded.includes("Untitled.obj"));
  assert.ok(downloaded.includes("Untitled.mtl"));

  const chooser = page.waitForEvent("filechooser");
  await click(page, 52, 21);
  await click(page, 100, 208);
  await click(page, 430, 208);
  await (await chooser).setFiles({name:"round-trip.obj", mimeType:"text/plain", buffer:Buffer.from(obj)});
  await page.waitForTimeout(600);
  await page.mouse.move(700, 600);
  await page.mouse.wheel(0, 500);
  await page.waitForTimeout(200);
  await click(page, 550, 525);
  await click(page, 700, 520);
  await page.waitForTimeout(300);
  const reopened = await save(page);
  assert.ok(reopened.vertices.length > 64);
  assert.ok(reopened.edges.length > 96);
  assert.ok(reopened.faces.length > 37);
  assert.equal(reopened.definitions.length, 2);
  assert.equal(reopened.instances.length, 4);
});

test("SKP export downloads a file that the browser importer can reopen", {timeout:180000}, async t => {
  const page = await editor(t);
  const source = await save(page);
  const pending = page.waitForEvent("download", {timeout:30000});
  await page.locator("#rysmo-canvas").focus();
  await page.evaluate(() => {
    window.__rysmoSkpBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoSkpBlob = blob;
      return createObjectURL(blob);
    };
  });
  await page.locator("#rysmo-canvas").focus();
  await click(page, 1212, 68);
  await page.waitForTimeout(200);
  await page.keyboard.type("Export SKP");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  await click(page, 550, 340);
  await click(page, 530, 422);
  await page.waitForTimeout(1500);
  await click(page, 522, 447);
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "Untitled.skp");
  const bytes = Buffer.from(await page.evaluate(async () =>
    Array.from(new Uint8Array(await window.__rysmoSkpBlob.arrayBuffer()))
  ));
  assert.ok(bytes.length > 1000);
  await click(page, 896, 232);
  await page.locator("#rysmo-canvas").focus();

  const chooser = page.waitForEvent("filechooser", {timeout:3000});
  await click(page, 52, 21);
  await click(page, 100, 244);
  await click(page, 430, 244);
  await (await chooser).setFiles({name:"round-trip.skp", mimeType:"application/octet-stream", buffer:bytes});
  await page.waitForTimeout(600);
  await page.mouse.move(700, 600);
  await page.mouse.wheel(0, 500);
  await page.waitForTimeout(200);
  await click(page, 575, 567);
  await page.waitForTimeout(500);
  const reopened = await save(page);
  assert.equal(reopened.faces.length, source.faces.length);
  assert.equal(reopened.edges.length, source.edges.length);
  assert.equal(reopened.vertices.length, source.vertices.length);
  assert.equal(reopened.definitions.length, source.definitions.length);
  assert.equal(reopened.instances.length, source.instances.length);
});

test("3DS export prepares and downloads a valid binary model", {timeout:180000}, async t => {
  const page = await editor(t);
  await page.evaluate(() => {
    window.__rysmo3dsBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmo3dsBlob = blob;
      return createObjectURL(blob);
    };
  });
  await click(page, 1212, 68);
  await page.keyboard.type("Export 3DS");
  await page.keyboard.press("Enter");
  await click(page, 532, 552);
  await page.waitForTimeout(1000);
  const pending = page.waitForEvent("download", {timeout:30000});
  await click(page, 516, 578);
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "model.3ds");
  const bytes = Buffer.from(await page.evaluate(async () =>
    Array.from(new Uint8Array(await window.__rysmo3dsBlob.arrayBuffer()))
  ));
  assert.ok(bytes.length > 1000);
  assert.equal(bytes.readUInt16LE(0), 0x4d4d, "3DS begins with the main 0x4d4d chunk");
  assert.equal(bytes.readUInt32LE(2), bytes.length, "main chunk length covers the exported file");
});

test("FBX export prepares and downloads a valid binary scene", {timeout:180000}, async t => {
  const page = await editor(t);
  await page.evaluate(() => {
    window.__rysmoFbxBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoFbxBlob = blob;
      return createObjectURL(blob);
    };
  });
  await click(page, 1212, 68);
  await page.keyboard.type("Export FBX");
  await page.keyboard.press("Enter");
  await click(page, 532, 510);
  await page.waitForTimeout(1000);
  const pending = page.waitForEvent("download", {timeout:30000});
  await click(page, 516, 586);
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "model.fbx");
  const bytes = Buffer.from(await page.evaluate(async () =>
    Array.from(new Uint8Array(await window.__rysmoFbxBlob.arrayBuffer()))
  ));
  assert.ok(bytes.length > 1000);
  assert.equal(bytes.subarray(0, 23).toString("binary"), "Kaydara FBX Binary  \0\x1a\0");
  assert.equal(bytes.readUInt32LE(23), 7400, "export uses FBX 7.4 binary format");
});

test("KMZ export packages its geographic scene and COLLADA model", {timeout:180000}, async t => {
  const page = await editor(t);
  await page.evaluate(() => {
    window.__rysmoKmzBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoKmzBlob = blob;
      return createObjectURL(blob);
    };
  });
  await click(page, 1212, 68);
  await page.keyboard.type("Export KMZ");
  await page.keyboard.press("Enter");
  await page.mouse.move(700, 570);
  await page.mouse.wheel(0, 600);
  await page.waitForTimeout(300);
  await click(page, 536, 608);
  await page.waitForTimeout(1000);
  await page.mouse.move(700, 570);
  await page.mouse.wheel(0, 200);
  await page.waitForTimeout(250);
  const pending = page.waitForEvent("download", {timeout:30000});
  await click(page, 520, 566);
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "model.kmz");
  const bytes = Buffer.from(await page.evaluate(async () =>
    Array.from(new Uint8Array(await window.__rysmoKmzBlob.arrayBuffer()))
  ));
  assert.equal(bytes.readUInt32LE(0), 0x04034b50, "KMZ begins with a ZIP local-file header");
  const entries = new Map();
  for (let offset = 0; offset + 30 <= bytes.length && bytes.readUInt32LE(offset) === 0x04034b50;) {
    const method = bytes.readUInt16LE(offset + 8);
    const size = bytes.readUInt32LE(offset + 18);
    const nameLength = bytes.readUInt16LE(offset + 26);
    const extraLength = bytes.readUInt16LE(offset + 28);
    const nameOffset = offset + 30;
    const dataOffset = nameOffset + nameLength + extraLength;
    const name = bytes.toString("utf8", nameOffset, nameOffset + nameLength);
    assert.equal(method, 0, `KMZ entry ${name} uses the supported stored method`);
    entries.set(name, bytes.subarray(dataOffset, dataOffset + size).toString("utf8"));
    offset = dataOffset + size;
  }
  assert.match(entries.get("doc.kml") ?? "", /<href>model\.dae<\/href>/);
  assert.match(entries.get("model.dae") ?? "", /<COLLADA[^>]+version="1\.4\.1"/);
});

test("STL export warns about open surfaces and can export them anyway", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await page.keyboard.press("Escape");
  await page.evaluate(() => {
    window.__rysmoStlBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoStlBlob = blob;
      return createObjectURL(blob);
    };
  });
  await click(page, 1212, 107);
  await page.keyboard.type("Export STL");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  await page.screenshot({path:resolve(root, "docs/verification/eframe-web-printability-warning-2026-12-03.png")});
  const pending = page.waitForEvent("download", {timeout:30000});
  await click(page, 974, 443);
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "browser-test.stl");
  const bytes = Buffer.from(await page.evaluate(async () =>
    Array.from(new Uint8Array(await window.__rysmoStlBlob.arrayBuffer()))
  ));
  assert.ok(bytes.subarray(0, 22).toString("ascii").startsWith("Rysmo STL"));
  const triangles = bytes.readUInt32LE(80);
  assert.equal(triangles, 2, "the open rectangle exports as two STL triangles after confirmation");
  assert.equal(bytes.length, 84 + triangles * 50, "binary STL length matches the declared triangle count");
});

test("3MF exports a printable PushPull box as a complete millimetre package", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await page.mouse.move(620, 440);
  await page.keyboard.press("r");
  await page.keyboard.press("ArrowUp");
  await click(page, 620, 440);
  await page.mouse.move(820, 560, {steps:8});
  await page.keyboard.type("2,1", {delay:80});
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  await page.keyboard.press("p");
  await page.mouse.move(720, 500);
  await click(page, 720, 500);
  await page.mouse.move(720, 450, {steps:8});
  await page.keyboard.type("1", {delay:80});
  await page.keyboard.press("Enter");
  await state(page, /dirty":"true/);
  await editorState(page, /Model: 6 faces \/ 12 edges/);
  await page.keyboard.press("Escape");
  const box = await save(page);
  assert.equal(box.faces.length, 6);
  assert.equal(box.edges.length, 12);
  assert.equal(box.vertices.length, 8);
  await page.evaluate(() => {
    window.__rysmo3mfBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmo3mfBlob = blob;
      return createObjectURL(blob);
    };
  });
  const pending = page.waitForEvent("download", {timeout:30000});
  await click(page, 1212, 107);
  await page.keyboard.type("Export 3MF");
  await page.keyboard.press("Enter");
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "browser-test.3mf");
  const bytes = Buffer.from(await page.evaluate(async () =>
    Array.from(new Uint8Array(await window.__rysmo3mfBlob.arrayBuffer()))
  ));
  assert.equal(bytes.readUInt32LE(0), 0x04034b50, "3MF begins with a ZIP local-file header");
  const entries = new Map();
  for (let offset = 0; offset + 30 <= bytes.length && bytes.readUInt32LE(offset) === 0x04034b50;) {
    const method = bytes.readUInt16LE(offset + 8);
    const size = bytes.readUInt32LE(offset + 18);
    const nameLength = bytes.readUInt16LE(offset + 26);
    const extraLength = bytes.readUInt16LE(offset + 28);
    const nameOffset = offset + 30;
    const dataOffset = nameOffset + nameLength + extraLength;
    const name = bytes.toString("utf8", nameOffset, nameOffset + nameLength);
    assert.equal(method, 0, `3MF entry ${name} uses the supported stored method`);
    entries.set(name, bytes.subarray(dataOffset, dataOffset + size).toString("utf8"));
    offset = dataOffset + size;
  }
  assert.ok(entries.has("[Content_Types].xml"));
  assert.match(entries.get("_rels/.rels") ?? "", /3dmodel\.model/);
  const model = entries.get("3D/3dmodel.model") ?? "";
  assert.match(model, /<model unit="millimeter"/);
  assert.match(model, /<object id="1"/);
  assert.equal((model.match(/<triangle /g) ?? []).length, 12, "the closed six-face box has twelve triangles");
  const coords = [...model.matchAll(/<vertex x="([^"]+)" y="([^"]+)" z="([^"]+)"\/>/g)]
    .map(match => match.slice(1).map(Number));
  assert.equal(coords.length, 8, "the box package retains its eight welded vertices");
  const bounds = [0,1,2].map(axis => [Math.min(...coords.map(p => p[axis])), Math.max(...coords.map(p => p[axis]))]);
  const size = bounds.map(([lo, hi]) => hi - lo).sort((a,b) => a-b);
  assert.ok(size.every((actual, index) => Math.abs(actual - [1000,1000,2000][index]) < 1e-6), `millimetre bounds: ${size}`);
});

test("COLLADA export downloads a valid metre-based scene", {timeout:180000}, async t => {
  const page = await editor(t);
  const pending = page.waitForEvent("download", {timeout:30000});
  await page.evaluate(() => {
    window.__rysmoDaeBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoDaeBlob = blob;
      return createObjectURL(blob);
    };
  });
  await click(page, 1212, 68);
  await page.keyboard.type("Export COLLADA");
  await page.keyboard.press("Enter");
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "Untitled.dae");
  const dae = await page.evaluate(() => window.__rysmoDaeBlob.text());
  assert.match(dae, /^<\?xml version="1.0" encoding="UTF-8"\?>/);
  assert.match(dae, /<COLLADA[^>]+version="1\.4\.1"/);
  assert.match(dae, /<unit name="meter" meter="1"\/>/);
  assert.match(dae, /<up_axis>Y_UP<\/up_axis>/);
  assert.match(dae, /<triangles/);
});

test("DXF export downloads metre-based 3D face geometry", {timeout:180000}, async t => {
  const page = await editor(t);
  const pending = page.waitForEvent("download", {timeout:30000});
  await page.evaluate(() => {
    window.__rysmoDxfBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoDxfBlob = blob;
      return createObjectURL(blob);
    };
  });
  await click(page, 1212, 68);
  await page.keyboard.type("Export DXF");
  await page.keyboard.press("Enter");
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "Untitled.dxf");
  const dxf = (await page.evaluate(() => window.__rysmoDxfBlob.text())).replaceAll("\r\n", "\n");
  assert.match(dxf, /^0\nSECTION\n2\nHEADER/);
  assert.match(dxf, /\$INSUNITS\n70\n6/);
  assert.match(dxf, /\n3DFACE\n/);
  assert.match(dxf, /\nENDSEC\n0\nEOF\s*$/);
});

test("glTF export downloads a valid binary glTF document", {timeout:180000}, async t => {
  const page = await editor(t);
  const pending = page.waitForEvent("download", {timeout:30000});
  await page.evaluate(() => {
    window.__rysmoGlbBlob = null;
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoGlbBlob = blob;
      return createObjectURL(blob);
    };
  });
  await click(page, 1212, 68);
  await page.keyboard.type("Export glTF");
  await page.keyboard.press("Enter");
  const download = await pending;
  assert.equal(await download.failure(), null);
  assert.equal(download.suggestedFilename(), "Untitled.glb");
  const bytes = Buffer.from(await page.evaluate(async () => Array.from(new Uint8Array(await window.__rysmoGlbBlob.arrayBuffer()))));
  assert.equal(bytes.subarray(0, 4).toString("ascii"), "glTF");
  assert.equal(bytes.readUInt32LE(4), 2);
  assert.equal(bytes.readUInt32LE(8), bytes.length);
  const jsonLength = bytes.readUInt32LE(12);
  assert.equal(bytes.subarray(16, 20).toString("ascii"), "JSON");
  const gltf = JSON.parse(bytes.subarray(20, 20 + jsonLength).toString("utf8").trim());
  assert.equal(gltf.asset.version, "2.0");
  assert.ok(gltf.meshes.length > 0);
});

test("drawing export downloads vector SVG and PDF files", {timeout:180000}, async t => {
  const page = await editor(t);
  await page.evaluate(() => {
    window.__rysmoDrawingBlobs = [];
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoDrawingBlobs.push(blob);
      return createObjectURL(blob);
    };
  });
  const downloaded = [];
  page.on("download", file => downloaded.push(file.suggestedFilename()));
  await click(page, 52, 21);
  await click(page, 100, 272);
  await page.waitForTimeout(300);
  await page.mouse.move(544, 672);
  await page.mouse.down();
  await page.waitForTimeout(100);
  await page.mouse.up();
  await page.waitForFunction(() => window.__rysmoDrawingBlobs.length >= 1, undefined, {timeout:30000});
  const svg = await page.evaluate(() => window.__rysmoDrawingBlobs[0].text());
  assert.match(svg, /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg"/);
  assert.match(svg, /<path /);
  assert.ok((svg.match(/<path /g) || []).length > 0);
  assert.ok(downloaded.includes("Drawing.svg"));

  await page.mouse.move(659, 672);
  await page.mouse.down();
  await page.waitForTimeout(100);
  await page.mouse.up();
  await page.waitForFunction(() => window.__rysmoDrawingBlobs.length >= 2, undefined, {timeout:30000});
  const pdf = await page.evaluate(async () => new TextDecoder().decode(await window.__rysmoDrawingBlobs[1].arrayBuffer()));
  assert.match(pdf, /^%PDF-1\./);
  assert.match(pdf, /\/Type \/Page/);
  assert.ok(downloaded.includes("Drawing.pdf"));
});

test("drawing sheets export all PDF pages and selected SVG", {timeout:180000}, async t => {
  const page = await editor(t);
  const model = await save(page);
  const firstSheet = {
    name:"Browser sheet",
    page_mm:[297,210],
    title_block:"Rysmo | Browser test",
    viewports:[
      {name:"Top",projection:"top",rect_mm:[12,12,130,150],scale:100,hidden_lines:true,dimensions:true,annotations:true,scene:null},
      {name:"Front",projection:"front",rect_mm:[155,12,130,150],scale:100,hidden_lines:true,dimensions:true,annotations:true,scene:null}
    ],
    notes:[]
  };
  model.sheets = [firstSheet, {...firstSheet,name:"Browser sheet 2",title_block:"Rysmo | Second page"}];
  await open(page, JSON.stringify(model), "browser-sheets.rysmo");
  await page.waitForFunction(
    () => document.getElementById("loading-status")?.dataset.model?.endsWith("browser-sheets.rysmo"),
    undefined,
    {timeout:30000}
  );
  await click(page, 1213, 107);
  // The command palette requests TextEdit focus on its first rendered frame.
  // Let that frame settle so the query cannot be lost and Enter cannot invoke
  // the default command from an empty search.
  await page.waitForTimeout(200);
  await page.keyboard.type("Drawing sheets");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  await page.mouse.move(700, 690);
  await page.mouse.wheel(0, 1200);
  await page.waitForTimeout(500);
  await page.evaluate(() => {
    window.__rysmoSheetBlobs = [];
    const createObjectURL = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      if (blob instanceof Blob) window.__rysmoSheetBlobs.push(blob);
      return createObjectURL(blob);
    };
  });
  const downloaded = [];
  page.on("download", file => downloaded.push(file.suggestedFilename()));
  await click(page, 590, 673);
  await page.waitForFunction(() => window.__rysmoSheetBlobs.length >= 1, undefined, {timeout:30000});
  const pdf = await page.evaluate(async () => new TextDecoder().decode(await window.__rysmoSheetBlobs[0].arrayBuffer()));
  assert.match(pdf, /^%PDF-1\./);
  assert.ok(/\/Type \/Pages \/Kids \[[^\]]+\] \/Count 2/.test(pdf), "PDF contains both sheet pages");
  assert.ok(downloaded.includes("drawing-sheets.pdf"));

  await click(page, 770, 673);
  await page.waitForFunction(() => window.__rysmoSheetBlobs.length >= 2, undefined, {timeout:30000});
  const svg = await page.evaluate(() => window.__rysmoSheetBlobs[1].text());
  assert.match(svg, /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg"/);
  assert.match(svg, /<path /);
  assert.ok(downloaded.includes("Browser sheet.svg"));
});

test("dirty tab close can be canceled or discarded", {timeout:180000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("l");
  await state(page, /tool":"Line/);
  await click(page, 620, 440);
  await click(page, 820, 520);
  await page.keyboard.press("Escape");
  await state(page, /dirty":"true/);
  await click(page, 288, 62);
  await page.waitForFunction(() => {
    const e = document.getElementById("loading-status");
    return e?.dataset.model?.endsWith("browser-test.rysmo") && e.dataset.dirty === "true";
  }, undefined, {timeout:30000});
  await page.mouse.move(640, 446);
  await page.mouse.down();
  await page.waitForTimeout(100);
  await page.mouse.up();
  await page.waitForFunction(() => {
    const e = document.getElementById("loading-status");
    return e?.dataset.model?.endsWith("browser-test.rysmo") && e.dataset.dirty === "true";
  }, undefined, {timeout:30000});
  await page.waitForTimeout(250);
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));

  await click(page, 288, 62);
  await page.waitForTimeout(150);
  await page.mouse.move(524, 446);
  await page.mouse.down();
  await page.waitForTimeout(100);
  await page.mouse.up();
  await page.waitForFunction(() => {
    const e = document.getElementById("loading-status");
    return e?.dataset.model === "Untitled";
  }, undefined, {timeout:30000});
  await state(page, /ready · .* triangles/);
});

test("work started before the recovery loads keeps the unsaved models of the last visit", {timeout:300000}, async t => {
  const page = await editor(t);
  page.on("dialog", dialog => dialog.accept());
  // A page of the same origin without the editor, so nothing else writes the database.
  await page.goto(`${base}/web_diagnostics.mjs`);
  const house = JSON.stringify({...JSON.parse(empty), vertices:[{id:1,p:[0,0,0]},{id:2,p:[2,0,0]}], edges:[{id:3,v:[1,2]}]});
  const newer = JSON.stringify({format:"rysmo",version:9999});
  await page.evaluate(async ({house, shed, newer}) => {
    const request = indexedDB.open("rysmo", 1);
    const db = await new Promise((ok, fail) => { request.onsuccess = () => ok(request.result); request.onerror = () => fail(request.error); });
    const change = db.transaction("state", "readwrite");
    change.objectStore("state").put({active:7, library:null, documents:[
      {id:7, name:"house.rysmo", text:house, dirty:true, handle:null},
      {id:8, name:"shed.rysmo", text:shed, dirty:false, handle:null},
      {id:9, name:"newer.rysmo", text:newer, dirty:true, handle:null},
    ]}, "workspace");
    await new Promise((ok, fail) => { change.oncomplete = ok; change.onabort = () => fail(change.error); });
    db.close();
  }, {house, shed:empty, newer});
  // Holds the stored workspace back until the test releases it.
  await page.addInitScript(() => {
    const held = [];
    const read = IDBObjectStore.prototype.get;
    window.__rysmoReleaseWorkspace = () => held.splice(0).forEach(deliver => deliver());
    let first = true;
    IDBObjectStore.prototype.get = function(key) {
      const request = read.call(this, key);
      if (key !== "workspace" || !first) return request;
      first = false;
      const later = {};
      request.onsuccess = () => held.push(() => { later.result = request.result; later.onsuccess(); });
      return later;
    };
  });
  await page.goto(`${base}/?diagnostics`, {timeout:120000});
  await page.waitForFunction(() => document.getElementById("loading-status")?.dataset.tool, undefined, {timeout:120000});
  await page.locator("#rysmo-canvas").focus();
  // The welcome screen is up while the workspace loads. Use its Open model button.
  await page.evaluate(text => { window.__rysmoNextOpenFile = {text, name:"browser-test.rysmo"}; }, boxWithInsetTopFace);
  await click(page, 351, 450);
  await state(page, /model":"browser-test/);
  await page.waitForTimeout(2000);
  const names = docs => docs?.map(doc => doc.name).sort();
  assert.deepEqual(names((await recoverySnapshot(page)).workspace.documents), ["house.rysmo", "newer.rysmo", "shed.rysmo"],
    "The stored workspace must stay as it is until the editor has read it");
  await page.evaluate(() => window.__rysmoReleaseWorkspace());
  const deadline = Date.now() + 60000;
  let workspace;
  do {
    await new Promise(ok => setTimeout(ok, 250));
    ({workspace} = await recoverySnapshot(page));
  } while (Date.now() < deadline && !workspace.documents.some(doc => doc.name === "browser-test.rysmo"));
  assert.deepEqual(names(workspace.documents), ["browser-test.rysmo", "house.rysmo"]);
  assert.equal(workspace.documents.find(doc => doc.id === workspace.active).name, "browser-test.rysmo");
  const recovered = workspace.documents.find(doc => doc.name === "house.rysmo");
  assert.equal(recovered.dirty, true);
  assert.equal(JSON.parse(recovered.text).edges.length, 1);
  assert.deepEqual(workspace.aside.map(doc => [doc.name, doc.text]), [["newer.rysmo", newer]]);
  await state(page, /model":"browser-test/);
});

test("dirty document survives reload through IndexedDB recovery", {timeout:300000}, async t => {
  const page = await editor(t);
  await open(page, empty);
  await state(page, /ready · 0 triangles/);
  await page.mouse.move(620, 440);
  await page.keyboard.press("l");
  await state(page, /tool":"Line/);
  await click(page, 620, 440);
  await click(page, 820, 520);
  await page.keyboard.press("Escape");
  await state(page, /dirty":"true/);
  // IndexedDB reads are asynchronous. Poll their awaited result on the Node side;
  // a Promise itself is truthy and cannot be used as a synchronous DOM predicate.
  const deadline = Date.now() + 90000;
  let committed, snapshot;
  while (Date.now() < deadline) {
    snapshot = await recoverySnapshot(page);
    const active = snapshot.workspace?.documents.find(doc => doc.id === snapshot.workspace.active);
    if (snapshot.current?.dirty && snapshot.current.name === "browser-test.rysmo"
        && JSON.parse(snapshot.current.text).edges?.length === 1
        && active?.dirty && active.name === "browser-test.rysmo"
        && JSON.parse(active.text).edges?.length === 1) {
      committed = snapshot;
      break;
    }
    await new Promise(ok => setTimeout(ok, 250));
  }
  await writeFile(resolve(artifacts, "recovery-before.json"), JSON.stringify(snapshot, null, 2));
  assert.ok(committed, "Recovery must commit the dirty model and active document before reload");
  page.on("dialog", dialog => dialog.accept());
  await page.goto(`${base}/?diagnostics`, {timeout:120000});
  await page.waitForFunction(() => { const e = document.getElementById("loading-status"); return e?.dataset.model && e?.dataset.tool; }, undefined, {timeout:120000});
  await writeFile(resolve(artifacts, "recovery-after.json"), JSON.stringify(await recoverySnapshot(page), null, 2));
  await state(page, /dirty":"true/);
  await page.locator("#rysmo-canvas").focus();
  const restored = await save(page);
  assert.equal(restored.edges.length, 1);
});
