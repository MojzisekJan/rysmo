// Eframe's custom bloom postprocess must remain usable on the WebGL2 backend.
import {after, before, test} from "node:test";
import assert from "node:assert/strict";
import {createServer} from "node:http";
import {readFile, mkdir} from "node:fs/promises";
import {resolve, extname, sep} from "node:path";
import {fileURLToPath} from "node:url";
import {launchBrowser} from "./browser-launch.mjs";

const {chromium} = await import(process.env.RYSMO_PLAYWRIGHT_MODULE || "playwright");
const root = resolve(fileURLToPath(new URL("../../", import.meta.url)));
const dist = resolve(process.env.RYSMO_WEB_DIST || resolve(root, "target/eframe-web"));
const artifacts = resolve(process.env.RYSMO_WEB_TEST_ARTIFACTS || resolve(root, "target/eframe-web-tests"));
const mime = {".html":"text/html", ".js":"text/javascript", ".mjs":"text/javascript", ".wasm":"application/wasm", ".png":"image/png"};
let server, base;

before(async () => {
  await readFile(resolve(dist, "index.html"));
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

test("WebGL bloom renders emissive model materials", {timeout:180000}, async t => {
  const browser = await launchBrowser(chromium);
  const page = await browser.newPage({viewport:{width:1280,height:800}, deviceScaleFactor:1});
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => { if (message.type() === "error") errors.push(message.text()); });
  t.after(async () => {
    await mkdir(artifacts, {recursive:true});
    await page.screenshot({path:resolve(artifacts, "webgl-bloom-emissive.png"), timeout:10000}).catch(()=>{});
    await browser.close();
    assert.deepEqual(errors, [], "WebGL bloom must not raise browser exceptions");
  });
  await page.addInitScript(() => {
    window.__rysmoNextOpenFile = null;
    window.showOpenFilePicker = undefined;
    window.showSaveFilePicker = undefined;
    const nativeClick = HTMLInputElement.prototype.click;
    HTMLInputElement.prototype.click = function() {
      const selected = window.__rysmoNextOpenFile;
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
  await page.goto(`${base}/?demo&diagnostics`, {timeout:240000});
  await page.waitForFunction(() => {
    const status = document.getElementById("loading-status");
    return status?.dataset.model && status?.dataset.tool;
  }, undefined, {timeout:240000});

  const points = [
    [1,0,0,0],[2,1,0,0],[3,1,1,0],[4,0,1,0],
    [5,0,0,1],[6,1,0,1],[7,1,1,1],[8,0,1,1],
  ];
  const edgePairs = [[1,2],[2,3],[3,4],[4,1],[5,6],[6,7],[7,8],[8,5],[1,5],[2,6],[3,7],[4,8]];
  const document = {
    format:"rysmo", version:2, length_unit:"m", display_units:"m",
    camera:{target:[0.5,0.5,0.5],distance:4,yaw:-0.9,pitch:0.8,fov_y:0.6108652381980153,parallel:false,eye_base_z:0},
    vertices:points.map(([id,x,y,z])=>({id,p:[x,y,z]})),
    edges:edgePairs.map(([a,b],index)=>({id:21+index,v:[a,b]})),
    faces:[
      {id:41,outer:[1,4,3,2]}, {id:42,outer:[5,6,7,8]},
      {id:43,outer:[1,2,6,5]}, {id:44,outer:[2,3,7,6]},
      {id:45,outer:[3,4,8,7]}, {id:46,outer:[4,1,5,8]},
    ],
    materials:[{id:1000,name:"Warm emitter",color:[1,0.35,0.08,1],glow:30}],
    style:{faces:"textured",lighting:"sun",edges:false,profiles:false,shadows:false,
      ambient_occlusion:false,sky:false,ground:false,atmosphere:false,background:[0,0,0]},
  };
  await page.evaluate(file => { window.__rysmoNextOpenFile = file; }, {
    text:JSON.stringify(document), name:"webgl-bloom-emissive.rysmo",
  });
  await page.locator("#rysmo-canvas").focus();
  await page.keyboard.press("Control+o");
  await page.waitForFunction(name => {
    const status = document.getElementById("loading-status");
    return status?.dataset.model?.replaceAll("\\", "/").split("/").at(-1) === name
      && /ready · .* triangles/.test(`${status.textContent || ""} ${JSON.stringify(status.dataset)}`);
  }, "webgl-bloom-emissive.rysmo", {timeout:120000});
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
  await page.waitForTimeout(300);
  assert.equal(errors.length, 0);
  assert.match(await page.locator("#loading-status").evaluate(el => el.dataset.model), /webgl-bloom-emissive\.rysmo$/);
});
