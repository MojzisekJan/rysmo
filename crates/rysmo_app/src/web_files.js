// The web build's files (crates/rysmo_app/src/web.rs).
//
// - The open document is autosaved into IndexedDB, so a reload or a closed tab does not
//   lose work, and the recent files are kept there too, each with a copy of its text.
// - Where the browser has the File System Access API (Chromium), Open and Save work on
//   the real file: Save writes it in place. Elsewhere a file comes in through a file
//   input and goes out as a download.
//
// The structure follows Heron Brush's web_files.js.

let database = null;
// The handle of the file the open document came from or was saved to, if any.
const newFile = handle => ({ handle, writing: null });
let current = newFile(null);
let session = 0;
let activeDocument = null;
const documentFiles = new Map();
// File handles belong to document tabs, never to the visible canvas.
export function activate_document(id) {
  if (activeDocument === id) return;
  if (activeDocument !== null) documentFiles.set(activeDocument, current);
  activeDocument = id;
  current = documentFiles.get(id) || newFile(null);
  documentFiles.set(id, current);
  session++;
}

const pendingFiles = new Map();
let nextFile = 0;
function stage_file(handle) {
  const token = ++nextFile;
  pendingFiles.set(token, handle);
  return token;
}
const RECENT_MAX = 8;

function open() {
  database ??= new Promise((resolve, reject) => {
    const request = indexedDB.open("rysmo", 1);
    request.onupgradeneeded = () => {
      const db = request.result;
      db.createObjectStore("state");   // "current" -> {name, text, dirty}; "recent" -> [names]
      db.createObjectStore("files");   // name -> text (a copy, for Open Recent)
      db.createObjectStore("handles"); // name -> FileSystemFileHandle
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  }).catch(error => {
    database = null;
    throw error;
  });
  return database;
}

async function get(store, key) {
  const db = await open();
  return new Promise((resolve, reject) => {
    const request = db.transaction(store).objectStore(store).get(key);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function put(store, key, value) {
  const db = await open();
  return new Promise((resolve, reject) => {
    const transaction = db.transaction(store, "readwrite");
    if (value === undefined) transaction.objectStore(store).delete(key);
    else transaction.objectStore(store).put(value, key);
    transaction.oncomplete = () => resolve();
    transaction.onerror = () => reject(transaction.error);
    transaction.onabort = () => reject(transaction.error || new Error("storage transaction aborted"));
  });
}

function warn(what, error) {
  console.warn(`Rysmo: ${what}`, error);
}

// Puts a file at the top of the recent list, keeping a copy of its text and its handle.
async function remember(name, text, handle) {
  try {
    await put("files", name, text);
    // A handle that cannot be stored (some browsers refuse) only costs writing in place
    // after a reload.
    await put("handles", name, handle || undefined).catch((error) => warn("could not keep the file's handle", error));
    const recent = ((await get("state", "recent")) || []).filter((n) => n !== name);
    recent.unshift(name);
    for (const dropped of recent.splice(RECENT_MAX)) {
      await put("files", dropped, undefined);
      await put("handles", dropped, undefined);
    }
    await put("state", "recent", recent);
  } catch (error) {
    warn("could not update the recent files", error);
  }
}

// {current: {name, text, dirty} or null, recent: [names]}, with the current file's
// handle staged until Rust accepts the parsed model.
export async function restore() {
  const started = session;
  try {
    const doc = (await get("state", "current")) || null;
    const recent = (await get("state", "recent")) || [];
    const handle = doc ? (await get("handles", doc.name)) || null : null;
    const token = doc && session === started ? stage_file(handle) : null;
    return { current: doc, recent, token };
  } catch (error) {
    warn("the browser's storage is not available", error);
    return { current: null, recent: [] };
  }
}

export async function recent_names() {
  try {
    return (await get("state", "recent")) || [];
  } catch {
    return [];
  }
}

export async function autosave(name, text, dirty) {
  try {
    await put("state", "current", { name, text, dirty });
    return true;
  } catch (error) {
    warn("could not keep the model", error);
    return false;
  }
}

// A new, empty document: no file behind it.
export function forget_file() {
  session++;
  current = newFile(null);
  if (activeDocument !== null) documentFiles.set(activeDocument, current);
  pendingFiles.clear();
}

// The editor calls this only after parsing and replacing the document successfully.
export function accept_open_file(token) {
  if (!pendingFiles.has(token)) return;
  current = newFile(pendingFiles.get(token));
  if (activeDocument !== null) documentFiles.set(activeDocument, current);
  session++;
  pendingFiles.delete(token);
}
// The same for a document in any tab.
export function accept_document_file(token, id) {
  if (id === activeDocument) return accept_open_file(token);
  if (!pendingFiles.has(token)) return;
  documentFiles.set(id, newFile(pendingFiles.get(token)));
  pendingFiles.delete(token);
}
export function reject_open_file(token) {
  pendingFiles.delete(token);
}

const types = [{ description: "Rysmo model", accept: { "application/json": [".rysmo"] } }];

// [name, text] of a file the user picks, or null when they cancel.
export async function pick_open() {
  if (window.top === window && typeof window.showOpenFilePicker === "function") {
    try {
      const [handle] = await window.showOpenFilePicker({ types });
      profile_sample("file_selected", 0, 0, 0);
      const text = await (await handle.getFile()).text();
      const token = stage_file(handle);
      await remember(handle.name, text, handle);
      return [handle.name, text, token];
    } catch (error) {
      if (error?.name === "AbortError") return null;
      warn("could not open through the file picker, choosing another way", error);
    }
  }
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".rysmo,application/json";
    input.hidden = true;
    document.body.appendChild(input);
    const finish = value => { input.remove(); resolve(value); };
    input.onchange = async () => {
      const file = input.files[0];
      if (!file) return finish(null);
      try {
        profile_sample("file_selected", 0, 0, 0);
        const text = await file.text();
        const token = stage_file(null);
        await remember(file.name, text, null);
        finish([file.name, text, token]);
      } catch (error) {
        warn("could not read the selected file", error);
        finish(null);
      }
    };
    input.oncancel = () => finish(null);
    input.click();
  });
}

// [name, text] of a recent file, from its stored copy.
export async function open_recent(name) {
  profile_sample("file_selected", 0, 0, 0);
  try {
    const text = await get("files", name);
    if (text === undefined) return null;
    const handle = (await get("handles", name)) || null;
    const token = stage_file(handle);
    await remember(name, text, handle);
    return [name, text, token];
  } catch (error) {
    warn("could not open the recent file", error);
    return null;
  }
}

async function write(handle, text) {
  const mode = { mode: "readwrite" };
  if ((await handle.queryPermission(mode)) !== "granted" && (await handle.requestPermission(mode)) !== "granted") {
    throw new Error("permission refused");
  }
  const writable = await handle.createWritable();
  try {
    await writable.write(text);
    await writable.close();
  } catch (error) {
    await writable.abort?.().catch(() => {});
    throw error;
  }
}

// Saves the document. Returns [name, how] with how "file" (written in place), "picked"
// (written to a newly chosen file) or "download", or null when the user cancels.
export function save(name, text, save_as) {
  // Keep one queue per document lifetime, including across tab switches. New/Open
  // replace the record, so an old save can never attach its handle to a new model.
  const owner = current;
  // A queued Save As must choose its destination during this user gesture,
  // even if writing it has to wait for a previous save to finish.
  const picked = save_as && owner.writing && can_pick_save() ? pick_save(name) : null;
  const run = () => save_file(owner, name, text, save_as, picked);
  // Start the first picker synchronously to preserve browser user activation.
  const job = owner.writing ? owner.writing.catch(() => {}).then(run) : run();
  owner.writing = job;
  const finished = () => { if (owner.writing === job) owner.writing = null; };
  job.then(finished, finished);
  return job;
}

function can_pick_save() {
  return window.top === window && typeof window.showSaveFilePicker === "function";
}
async function pick_save(name) {
  try { return { handle: await window.showSaveFilePicker({ suggestedName: name, types }) }; }
  catch (error) { return { error }; } // Cancellation can arrive before the queue advances.
}

async function save_file(owner, name, text, save_as, picked) {
  const file = owner.handle;
  if (file && !save_as) {
    try {
      await write(file, text);
      await remember(file.name, text, file);
      return [file.name, "file"];
    } catch (error) {
      warn("could not write the file, choosing another way", error);
    }
  }
  if (can_pick_save()) {
    try {
      const result = await (picked || pick_save(name));
      if (result.error) throw result.error;
      const handle = result.handle;
      await write(handle, text);
      owner.handle = handle;
      await remember(handle.name, text, handle);
      return [handle.name, "picked"];
    } catch (error) {
      if (error?.name === "AbortError") return null;
      warn("could not save through the file picker, downloading instead", error);
    }
  }
  download(name, new TextEncoder().encode(text), "application/json");
  owner.handle = null;
  await remember(name, text, null);
  return [name, "download"];
}

// Hands the browser a file to save in its downloads.
export function download(name, bytes, mime) {
  const url = URL.createObjectURL(new Blob([bytes.slice()], { type: mime }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

// Image picking leaves the open model's file handle and recent-file list intact.
export function pick_texture_image() {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "image/png,image/jpeg,.png,.jpg,.jpeg";
    input.onchange = async () => {
      const file = input.files[0];
      if (!file) return resolve(null);
      try { resolve([file.name, new Uint8Array(await file.arrayBuffer())]); }
      catch (error) { warn("could not read texture image", error); resolve(null); }
    };
    input.oncancel = () => resolve(null);
    input.click();
  });
}

// Keep editor shortcuts from opening browser bookmarks or file dialogs while the
// canvas has focus. Copy/cut/paste events remain available to egui text fields.
let shortcutsInstalled = false;
export function install_shortcuts() {
  if (shortcutsInstalled) return;
  shortcutsInstalled = true;
  window.addEventListener("keydown", event => {
    if (event.target?.tagName !== "CANVAS") return;
    if (event.key === "F1" && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      return;
    }
    if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
    if (["a", "d", "s", "o", "n", "z", "y"].includes(event.key.toLowerCase())) {
      event.preventDefault();
    }
  }, {capture: true});
}

// Keep this independent of the delayed IndexedDB autosave.
let unsavedChanges = false;
export function set_unsaved_changes(dirty) { unsavedChanges = dirty; }
window.addEventListener("beforeunload", (event) => {
  if (!unsavedChanges) return;
  event.preventDefault();
  event.returnValue = "";
});

// Opt-in QA output, consumed by web_diagnostics.mjs. No storage or network traffic.
export function set_render_diagnostics(text) {
  const panel = document.getElementById("web-diagnostics");
  if (panel) {
    panel.dataset.editor = text;
    panel.dataset.editorUpdated = String(Date.now());
  }
}

// Application preferences, independent of the model and its undo history.
export function get_autosave_settings() {
  try {
    const value = JSON.parse(window.localStorage.getItem("rysmo.autosave"));
    if (typeof value?.enabled === "boolean" && Number.isInteger(value.minutes) && value.minutes >= 1 && value.minutes <= 120) {
      return [value.enabled, value.minutes];
    }
  } catch { /* Storage can be blocked in embedded/private browsing. */ }
  return [true, 1];
}

export function set_autosave_settings(enabled, minutes) {
  try {
    window.localStorage.setItem("rysmo.autosave", JSON.stringify({ enabled, minutes }));
  } catch { /* The current session can still use these preferences. */ }
}

// Device preferences are independent of model recovery and its save interval.
export function load_preferences() {
  try { return window.localStorage.getItem("rysmo.preferences.v1"); }
  catch { return null; }
}
export function save_preferences(text) {
  try { window.localStorage.setItem("rysmo.preferences.v1", text); return true; }
  catch { return false; }
}

// Independent data imports never replace the model's Open/Save file handle.
export function pick_data_file(accept, maxBytes) {
  return new Promise(resolve => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = accept;
    let settled = false;
    const finish = value => {
      if (settled) return;
      settled = true;
      input.remove();
      resolve(value);
    };
    input.onchange = async () => {
      const file = input.files[0];
      if (!file) return finish(null);
      if (file.size > maxBytes) return finish({error: "Import file is too large."});
      try { finish([file.name, new Uint8Array(await file.arrayBuffer())]); }
      catch (error) { finish({error: `Cannot read ${file.name}: ${error.message || error}`}); }
    };
    input.oncancel = () => finish(null);
    input.style.display = "none";
    document.body.appendChild(input);
    input.click();
  });
}

// Serialize writes so an older workspace snapshot cannot finish after a newer one.
let workspaceWrites = Promise.resolve();
// Models the editor could not reopen. They travel with every stored workspace, since each
// one replaces the last, and are offered again on the next visit.
const asideDocuments = [];
export function set_document_aside(name, text, token) {
  asideDocuments.push({ name, text, dirty: true, handle: pendingFiles.get(token) || null });
  pendingFiles.delete(token);
}
export function save_workspace(json) {
  let data;
  try { data = JSON.parse(json); } catch { return Promise.resolve(false); }
  return queue_workspace(data);
}

// Texts are already immutable JS strings. Do not embed and parse them as JSON.
export function save_workspace_parts(metadata, texts) {
  let data;
  try { data = JSON.parse(metadata); } catch { return Promise.resolve(false); }
  if (!data || !Array.isArray(data.documents) || data.documents.length > 16 ||
      !Array.isArray(texts) || texts.length !== data.documents.length) return Promise.resolve(false);
  for (let i = 0; i < texts.length; i++) {
    const doc = data.documents[i];
    if (!doc || typeof doc !== "object" || Array.isArray(doc) || typeof texts[i] !== "string") return Promise.resolve(false);
    doc.text = texts[i];
  }
  return queue_workspace(data);
}

function queue_workspace(data) {
  for (const doc of data.documents) {
    doc.handle = (doc.id === activeDocument ? current : documentFiles.get(doc.id))?.handle || null;
  }
  if (asideDocuments.length) data.aside = asideDocuments.map(doc => ({ ...doc }));
  workspaceWrites = workspaceWrites.catch(() => {}).then(async () => {
    try { await put("state", "workspace", data); return true; }
    catch (error) {
      if (error?.name === "DataCloneError") {
        // A browser may support model storage while refusing file-handle cloning.
        for (const doc of data.documents.concat(data.aside || [])) doc.handle = null;
        try { await put("state", "workspace", data); return true; } catch { /* report below */ }
      }
      warn("could not keep the document workspace", error); return false;
    }
  });
  return workspaceWrites;
}
export async function restore_workspace() {
  try {
    const data = await get("state", "workspace");
    if (!data || !Array.isArray(data.documents) || data.documents.length > 16) return null;
    const aside = Array.isArray(data.aside) ? data.aside.map(doc => ({ ...doc, aside: true })) : [];
    return { active: data.active, library: data.library, documents: data.documents.concat(aside).map(doc => ({
      id: doc.id, name: doc.name, text: doc.text, dirty: doc.dirty, aside: doc.aside === true,
      token: stage_file(doc.handle || null)
    })) };
  } catch (error) { warn("could not restore document workspace", error); return null; }
}

export function forget_document(id) { documentFiles.delete(id); }

// Diagnostic-only samples are bounded and stay in this page. No persistence or network.
function profiling() {
  if (!new URLSearchParams(location.search).has("diagnostics")) return null;
  return window.rysmoPerformance ||= { samples: [], milestones: [], dropped: 0, gpu: { supported: false }, memory: null };
}
export function profile_sample(stage, milliseconds, generation, revision) {
  const profile = profiling();
  if (!profile) return;
  if (profile.samples.length >= 4096) { profile.samples.shift(); profile.dropped++; }
  if (stage === "editor_update") profile.editorUpdates = (profile.editorUpdates || 0) + 1;
  const sample = { stage, milliseconds, time: performance.now(), generation: String(generation), revision: String(revision), wasmBytes: profile.memory?.buffer.byteLength ?? null };
  profile.samples.push(sample);
  if (["file_selected", "model_open", "model_installed", "surfaces_ready", "surfaces_uploaded"].includes(stage)) {
    if (profile.milestones.length >= 256) profile.milestones.shift();
    profile.milestones.push(sample);
  }
}
let gpuTimer = null;
export function profile_gpu_begin() {
  const profile = profiling();
  if (!profile) return;
  profile.renderStart = performance.now();
  // An isolated QA harness can supply the context without patching normal sessions.
  const gl = window.rysmoProfileGL;
  if (!gl) return;
  if (!gpuTimer) {
    const ext = gl.getExtension("EXT_disjoint_timer_query_webgl2");
    profile.gpu.supported = !!ext;
    gpuTimer = { gl, ext, pending: [], active: null };
  }
  const { ext, pending } = gpuTimer;
  if (!ext) return;
  try {
    const disjoint = gl.getParameter(ext.GPU_DISJOINT_EXT);
    for (let i = pending.length - 1; i >= 0; i--) {
      const query = pending[i];
      if (disjoint || gl.getQueryParameter(query, gl.QUERY_RESULT_AVAILABLE)) {
        if (!disjoint) profile_sample("gpu_elapsed", gl.getQueryParameter(query, gl.QUERY_RESULT) / 1e6, 0n, 0n);
        gl.deleteQuery(query); pending.splice(i, 1);
      }
    }
    if (!disjoint && pending.length < 8 && !gl.getQuery(gl.TIME_ELAPSED_EXT ?? ext.TIME_ELAPSED_EXT, gl.CURRENT_QUERY)) {
      const query = gl.createQuery();
      gl.beginQuery(ext.TIME_ELAPSED_EXT, query); gpuTimer.active = query;
    }
  } catch (error) { profile.gpu.error = String(error); gpuTimer.ext = null; }
}
export function profile_gpu_assets() {
  const profile = profiling();
  if (profile?.renderStart != null) profile_sample("asset_prepare_cpu", performance.now() - profile.renderStart, 0n, 0n);
}
export function profile_gpu_end() {
  const profile = profiling();
  if (!profile) return;
  if (profile.renderStart != null) profile_sample("render_cpu", performance.now() - profile.renderStart, 0n, 0n);
  if (gpuTimer?.active) {
    try {
      gpuTimer.gl.endQuery(gpuTimer.ext.TIME_ELAPSED_EXT);
      gpuTimer.pending.push(gpuTimer.active);
    } catch (error) { profile.gpu.error = String(error); }
    gpuTimer.active = null;
  }
}
window.addEventListener("TrunkApplicationStarted", event => {
  const profile = profiling();
  if (profile && event.detail?.wasm?.memory instanceof WebAssembly.Memory) profile.memory = event.detail.wasm.memory;
});
