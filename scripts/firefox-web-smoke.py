#!/usr/bin/env python3
"""Run a dependency-free headless Firefox modeling smoke against a web build.

Firefox's built-in Marionette protocol is used so this does not need
geckodriver, Selenium, Playwright, or a display server. It checks startup,
rectangle creation and Undo/Redo, then stores screenshots and a JSON report.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import http.server
import json
import re
import shutil
import socket
import subprocess
import tempfile
import threading
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, _format: str, *_args: Any) -> None:
        pass

    def end_headers(self) -> None:
        self.send_header("Cache-Control", "no-store")
        super().end_headers()


class Marionette:
    def __init__(self, client: socket.socket):
        self.client = client
        self.buffer = b""

    def read_message(self) -> Any:
        while b":" not in self.buffer:
            chunk = self.client.recv(65536)
            if not chunk:
                raise ConnectionError("Firefox closed the Marionette connection")
            self.buffer += chunk

        prefix, rest = self.buffer.split(b":", 1)
        prefix = prefix.strip()
        if not prefix.isdigit():
            raise ValueError(f"Invalid Marionette frame length: {prefix!r}")
        length = int(prefix)
        while len(rest) < length:
            chunk = self.client.recv(65536)
            if not chunk:
                raise ConnectionError("Firefox closed a Marionette message")
            rest += chunk

        body, self.buffer = rest[:length], rest[length:]
        return json.loads(body)

    def command(self, command_id: int, name: str, params: dict[str, Any] | None = None) -> Any:
        payload = json.dumps([0, command_id, name, params or {}], separators=(",", ":")).encode()
        self.client.sendall(str(len(payload)).encode() + b":" + payload)
        while True:
            response = self.read_message()
            if len(response) > 1 and response[1] == command_id:
                if response[2] is not None:
                    raise RuntimeError(f"{name}: {response[2]}: {response[3]}")
                return response[3]


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def restored_camera(dataset: dict[str, str], camera: dict[str, float]) -> dict[str, float]:
    """The camera the editor reports; an error when it is missing or not the saved one."""
    restored = {}
    for name, key in (("distance", "cameraDistance"), ("yaw", "cameraYaw")):
        value = restored[name] = float(dataset.get(key, "nan"))
        # A missing value is NaN, which no comparison accepts.
        if not abs(value - float(camera.get(name, value))) <= 1e-6:
            raise RuntimeError(f"Saved camera {name} was not restored: {value}")
    return restored


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dist", type=Path, default=Path("target/eframe-web"), help="staged web build directory")
    parser.add_argument("--firefox", default=shutil.which("firefox") or "/usr/bin/firefox")
    parser.add_argument("--output-dir", type=Path, default=Path("target/firefox-web-smoke"))
    parser.add_argument("--timeout", type=int, default=120, help="maximum seconds to wait for editor startup")
    parser.add_argument("--fixture", type=Path, help="open and capture this existing .rysmo file instead of modeling a new box")
    args = parser.parse_args()

    dist = args.dist.resolve()
    wasm = dist / "rysmo_eframe_web_bg.wasm"
    if not (dist / "index.html").is_file() or not wasm.is_file():
        parser.error(f"not a staged eframe web build: {dist}")
    # Everything that can fail on bad arguments comes before Firefox starts.
    if args.fixture:
        fixture_path = args.fixture.resolve()
        fixture_text = fixture_path.read_text()
        fixture = json.loads(fixture_text)
    browser = subprocess.run([args.firefox, "--version"], check=True, capture_output=True, text=True).stdout.strip()

    args.output_dir.mkdir(parents=True, exist_ok=True)
    welcome_screenshot = args.output_dir / "firefox-welcome.png"
    screenshot = args.output_dir / "firefox-editor.png"
    report_path = args.output_dir / "report.json"
    profile = Path(tempfile.mkdtemp(prefix="rysmo-firefox-smoke-"))
    log_path = args.output_dir / "firefox.log"
    handler = lambda *a, **kw: QuietHandler(*a, directory=str(dist), **kw)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    log_file = log_path.open("wb")
    firefox = subprocess.Popen(
        [args.firefox, "--headless", "--marionette", "--remote-allow-hosts", "127.0.0.1",
         "-no-remote", "-profile", str(profile), "about:blank"],
        stdout=log_file,
        stderr=subprocess.STDOUT,
    )
    client = None
    driver = None
    result: dict[str, Any] = {
        "checked_at_utc": datetime.now(timezone.utc).isoformat(),
        "browser": browser,
        "dist": str(dist),
        "wasm_bytes": wasm.stat().st_size,
        "wasm_sha256": sha256(wasm),
        "screenshot": str(screenshot.resolve()),
        "firefox_log": str(log_path.resolve()),
    }
    if args.fixture:
        result["fixture"] = {"path": str(fixture_path), "sha256": sha256(fixture_path), "faces": len(fixture.get("faces", [])), "edges": len(fixture.get("edges", []))}

    try:
        deadline = time.monotonic() + 40
        while time.monotonic() < deadline:
            if firefox.poll() is not None:
                raise RuntimeError(f"Firefox exited with status {firefox.returncode}")
            try:
                client = socket.create_connection(("127.0.0.1", 2828), timeout=1)
                break
            except OSError:
                time.sleep(0.2)
        if client is None:
            raise TimeoutError("Firefox did not open its Marionette port 2828")

        client.settimeout(20)
        driver = Marionette(client)
        result["marionette"] = driver.read_message()
        driver.command(1, "WebDriver:NewSession", {"capabilities": {"alwaysMatch": {"pageLoadStrategy": "none"}}})
        result["window_rect"] = driver.command(2, "WebDriver:SetWindowRect", {
            "x": 0, "y": 0, "width": 1280, "height": 886,
        })
        query = "?demo&diagnostics" if args.fixture else "?diagnostics"
        url = f"http://127.0.0.1:{server.server_port}/index.html{query}"
        result["url"] = url
        driver.command(3, "WebDriver:Navigate", {"url": url})

        deadline = time.monotonic() + args.timeout
        state = None
        command_id = 4
        while time.monotonic() < deadline:
            response = driver.command(command_id, "WebDriver:ExecuteScript", {
                "script": "return (()=>{const s=document.querySelector('#loading-status'),c=document.querySelector('#rysmo-canvas'),d=document.querySelector('#web-diagnostics');return {title:document.title,status:s?.textContent||'',dataset:s?{...s.dataset}:{},canvas:!!c,canvasSize:c?{width:c.width,height:c.height}:null,rendererBackend:c?.dataset.wgpuBackend||null,editor:d?.dataset.editor||''}})()",
                "args": [],
            })
            command_id += 1
            state = response.get("value") if isinstance(response, dict) else None
            if isinstance(state, dict) and (state.get("dataset", {}).get("model") or "Cannot start" in state.get("status", "")):
                break
            time.sleep(1)

        result["welcome_state"] = state
        if not isinstance(state, dict) or not state.get("dataset", {}).get("model"):
            raise TimeoutError(f"Editor did not become ready; last state: {json.dumps(state)}")

        if args.fixture:
            name = fixture_path.name
            inject = """
                window.showOpenFilePicker = undefined;
                window.__rysmoNextOpenFile = {text: arguments[0], name: arguments[1]};
                const nativeClick = HTMLInputElement.prototype.click;
                HTMLInputElement.prototype.click = function() {
                  const selected = window.__rysmoNextOpenFile;
                  if (this.type === 'file' && this.accept.includes('.rysmo') && selected) {
                    window.__rysmoNextOpenFile = null;
                    const transfer = new DataTransfer();
                    transfer.items.add(new File([selected.text], selected.name, {type:'application/json'}));
                    this.files = transfer.files;
                    this.dispatchEvent(new Event('change', {bubbles:true}));
                    return;
                  }
                  return nativeClick.call(this);
                };
                document.getElementById('rysmo-canvas')?.focus();
                return true;
            """
            driver.command(command_id, "WebDriver:ExecuteScript", {"script": inject, "args": [fixture_text, name]})
            command_id += 1
            driver.command(command_id, "WebDriver:PerformActions", {"actions": [{
                "type": "key", "id": "keyboard", "actions": [
                    {"type": "keyDown", "value": "\ue009"}, {"type": "keyDown", "value": "o"},
                    {"type": "keyUp", "value": "o"}, {"type": "keyUp", "value": "\ue009"},
                ],
            }]})
            command_id += 1
            deadline = time.monotonic() + args.timeout
            loaded = None
            while time.monotonic() < deadline:
                response = driver.command(command_id, "WebDriver:ExecuteScript", {
                    "script": "return (()=>{const s=document.querySelector('#loading-status'),c=document.querySelector('#rysmo-canvas'),d=document.querySelector('#web-diagnostics');return {status:s?.textContent||'',dataset:s?{...s.dataset}:{},canvasSize:c?{width:c.width,height:c.height}:null,rendererBackend:c?.dataset.wgpuBackend||null,editor:d?.dataset.editor||''}})()",
                    "args": [],
                })
                command_id += 1
                loaded = response.get("value") if isinstance(response, dict) else None
                model_name = str((loaded or {}).get("dataset", {}).get("model", "")).replace("\\", "/").split("/")[-1]
                if model_name == name:
                    break
                time.sleep(0.5)
            if not isinstance(loaded, dict) or model_name != name:
                raise TimeoutError(f"Fixture was not opened; last state: {json.dumps(loaded)}")
            result["opened_state"] = loaded
            expected_faces = len(fixture.get("faces", []))
            expected_edges = len(fixture.get("edges", []))
            expected_topology = f"Model: {expected_faces} faces / {expected_edges} edges"
            if expected_topology not in loaded.get("editor", ""):
                raise RuntimeError(f"Unexpected fixture topology; expected {expected_topology}, got {loaded.get('editor')!r}")
            result["restored_camera"] = restored_camera(loaded["dataset"], fixture.get("camera", {}))
            time.sleep(2.2)
            driver.command(command_id, "WebDriver:ExecuteScript", {"script": "document.querySelector('#web-diagnostics')?.remove(); [...document.querySelectorAll('button')].filter(b=>['Reset profile','View profile','Download profile'].includes(b.textContent)).forEach(b=>b.parentElement.remove()); return true", "args": []})
            command_id += 1
            time.sleep(0.5)
            capture = driver.command(command_id, "WebDriver:TakeScreenshot")
            fixture_screenshot = args.output_dir / "firefox-fixture.png"
            fixture_screenshot.write_bytes(base64.b64decode(capture["value"]))
            result["fixture_screenshot"] = str(fixture_screenshot.resolve())
            result["fixture_screenshot_sha256"] = sha256(fixture_screenshot)
            result["status"] = "passed"
            print(json.dumps(result, indent=2, ensure_ascii=False))
            return 0

        screenshot_response = driver.command(command_id, "WebDriver:TakeScreenshot")
        welcome_screenshot.write_bytes(base64.b64decode(screenshot_response["value"]))
        result["welcome_screenshot_sha256"] = sha256(welcome_screenshot)
        viewport_response = driver.command(command_id + 1, "WebDriver:ExecuteScript", {
            "script": "return {width:innerWidth,height:innerHeight}", "args": [],
        })
        viewport = viewport_response["value"]
        result["viewport"] = viewport
        command_id += 2
        # The middle welcome card creates a metre-based model, matching the
        # browser acceptance fixture's units and its 2 × 1 dimension inputs.
        x = round(viewport["width"] * 0.5)
        y = round(viewport["height"] * 0.465)
        driver.command(command_id, "WebDriver:PerformActions", {"actions": [{
            "type": "pointer", "id": "mouse", "parameters": {"pointerType": "mouse"},
            "actions": [
                {"type": "pointerMove", "origin": "viewport", "x": x, "y": y, "duration": 100},
                {"type": "pointerDown", "button": 0},
                {"type": "pointerUp", "button": 0},
            ],
        }]})
        driver.command(command_id + 1, "WebDriver:ReleaseActions")
        time.sleep(2)

        def evaluate(script: str) -> Any:
            nonlocal command_id
            response = driver.command(command_id, "WebDriver:ExecuteScript", {"script": script, "args": []})
            command_id += 1
            return response.get("value") if isinstance(response, dict) else None

        special_keys = {"ArrowUp": "\ue013", "Enter": "\ue007", "Escape": "\ue00c",
                        "Control": "\ue009", "Shift": "\ue008"}

        def press(keys: list[str]) -> None:
            nonlocal command_id
            values = [special_keys.get(key, key) for key in keys]
            actions = [{"type": "keyDown", "value": value} for value in values]
            actions.extend({"type": "keyUp", "value": value} for value in reversed(values))
            driver.command(command_id, "WebDriver:PerformActions", {"actions": [
                {"type": "key", "id": "keyboard", "actions": actions},
            ]})
            command_id += 1

        def move_pointer(px: int, py: int) -> None:
            nonlocal command_id
            driver.command(command_id, "WebDriver:PerformActions", {"actions": [{
                "type": "pointer", "id": "mouse", "parameters": {"pointerType": "mouse"},
                "actions": [{"type": "pointerMove", "origin": "viewport", "x": px, "y": py, "duration": 100}],
            }]})
            command_id += 1

        def click_pointer(px: int, py: int) -> None:
            nonlocal command_id
            driver.command(command_id, "WebDriver:PerformActions", {"actions": [{
                "type": "pointer", "id": "mouse", "parameters": {"pointerType": "mouse"},
                "actions": [
                    {"type": "pointerMove", "origin": "viewport", "x": px, "y": py, "duration": 100},
                    {"type": "pointerDown", "button": 0},
                    {"type": "pointerUp", "button": 0},
                ],
            }]})
            command_id += 1

        rectangle_triangles = 0
        box_triangles = 0

        def triangle_count(state: dict[str, Any]) -> int:
            match = re.search(r"ready · (\d+) triangles", state.get("status", ""))
            return int(match.group(1)) if match else -1

        def wait_for_state(condition: str, timeout: int = 20) -> dict[str, Any]:
            deadline = time.monotonic() + timeout
            current: dict[str, Any] = {}
            while time.monotonic() < deadline:
                value = evaluate("return (()=>{const s=document.querySelector('#loading-status'),c=document.querySelector('#rysmo-canvas'),d=document.querySelector('#web-diagnostics');return {status:s?.textContent||'',dataset:s?{...s.dataset}:{},rendererBackend:c?.dataset.wgpuBackend||null,editor:d?.dataset.editor||''}})()")
                current = value if isinstance(value, dict) else {}
                if condition == "rectangle-tool" and current.get("dataset", {}).get("tool") == "Rectangle":
                    return current
                if condition == "push-pull-tool" and current.get("dataset", {}).get("tool") == "Push/Pull":
                    return current
                if condition == "rectangle" and current.get("dataset", {}).get("dirty") == "true" and triangle_count(current) > 0:
                    return current
                if condition == "box" and current.get("dataset", {}).get("dirty") == "true" and triangle_count(current) > rectangle_triangles:
                    return current
                if condition == "undo-rectangle" and triangle_count(current) == 0 and current.get("dataset", {}).get("dirty") == "false" and "undo 0" in current.get("editor", ""):
                    return current
                if condition == "undo-box" and triangle_count(current) == rectangle_triangles and current.get("dataset", {}).get("dirty") == "true" and "undo 1" in current.get("editor", ""):
                    return current
                if condition == "redo-box" and triangle_count(current) == box_triangles and current.get("dataset", {}).get("dirty") == "true" and "undo 2" in current.get("editor", ""):
                    return current
                time.sleep(0.5)
            raise TimeoutError(f"Timed out waiting for {condition}; last state: {json.dumps(current)}")

        model_state = evaluate("return (()=>{const s=document.querySelector('#loading-status'),c=document.querySelector('#rysmo-canvas');return {status:s?.textContent||'',dataset:s?{...s.dataset}:{},rendererBackend:c?.dataset.wgpuBackend||null}})()")
        if not isinstance(model_state, dict) or not model_state.get("dataset", {}).get("model"):
            raise RuntimeError(f"New-model click did not open a document: {json.dumps(model_state)}")
        result["new_model_click"] = {"template": "Metres", "coordinates": {"x": x, "y": y}, "state": model_state}
        # Match the established editor workflow: dimensioned rectangle,
        # Push/Pull into a solid, and Undo/Redo of that solid operation.
        evaluate("document.getElementById('rysmo-canvas')?.focus(); return true")
        move_pointer(620, 440)
        time.sleep(0.25)
        press(["r"])
        result["rectangle_tool"] = wait_for_state("rectangle-tool")
        press(["ArrowUp"])
        click_pointer(620, 440)
        move_pointer(820, 560)
        time.sleep(0.25)
        for character in "2,1":
            press([character])
            time.sleep(0.08)
        press(["Enter"])
        result["rectangle"] = wait_for_state("rectangle")
        rectangle_triangles = triangle_count(result["rectangle"])
        result["rectangle_triangles"] = rectangle_triangles
        screenshot_response = driver.command(command_id, "WebDriver:TakeScreenshot")
        rectangle_screenshot = args.output_dir / "firefox-rectangle.png"
        rectangle_screenshot.write_bytes(base64.b64decode(screenshot_response["value"]))
        result["rectangle_screenshot_sha256"] = sha256(rectangle_screenshot)
        command_id += 1
        press(["Escape"])
        press(["p"])
        result["push_pull_tool"] = wait_for_state("push-pull-tool")
        move_pointer(720, 500)
        time.sleep(0.25)
        click_pointer(720, 500)
        move_pointer(720, 450)
        time.sleep(0.25)
        press(["1"])
        press(["Enter"])
        result["box"] = wait_for_state("box")
        box_triangles = triangle_count(result["box"])
        result["box_triangles"] = box_triangles
        press(["Escape"])
        press(["Control", "z"])
        result["undo"] = wait_for_state("undo-box")
        press(["Control", "Shift", "z"])
        result["redo"] = wait_for_state("redo-box")
        time.sleep(2.2)
        box_screenshot = args.output_dir / "firefox-box.png"
        screenshot_response = driver.command(command_id, "WebDriver:TakeScreenshot")
        box_screenshot.write_bytes(base64.b64decode(screenshot_response["value"]))
        result["box_screenshot_sha256"] = sha256(box_screenshot)
        command_id += 1
        press(["Escape"])
        press(["Shift", "z"])
        time.sleep(2.2)
        result["zoom_extents"] = evaluate("return (()=>{const s=document.querySelector('#loading-status'),c=document.querySelector('#rysmo-canvas'),d=document.querySelector('#web-diagnostics');return {status:s?.textContent||'',dataset:s?{...s.dataset}:{},rendererBackend:c?.dataset.wgpuBackend||null,editor:d?.dataset.editor||''}})()")
        command_id += 1
        screenshot_response = driver.command(command_id, "WebDriver:TakeScreenshot")
        screenshot.write_bytes(base64.b64decode(screenshot_response["value"]))
        result["screenshot_sha256"] = sha256(screenshot)
        result["screenshot_bytes"] = screenshot.stat().st_size
        result["status"] = "passed"
        driver.command(command_id + 1, "WebDriver:DeleteSession")
    except Exception as error:
        result["status"] = "failed"
        result["error"] = f"{type(error).__name__}: {error}"
        if client and driver and firefox.poll() is None:
            try:
                failure_capture = driver.command(command_id, "WebDriver:TakeScreenshot")
                screenshot.write_bytes(base64.b64decode(failure_capture["value"]))
                result["failure_screenshot_sha256"] = sha256(screenshot)
            except Exception as capture_error:
                result["failure_capture_error"] = f"{type(capture_error).__name__}: {capture_error}"
    finally:
        if client:
            client.close()
        firefox.terminate()
        try:
            firefox.wait(timeout=10)
        except subprocess.TimeoutExpired:
            firefox.kill()
            firefox.wait()
        log_file.close()
        server.shutdown()
        server.server_close()
        shutil.rmtree(profile, ignore_errors=True)
        report_path.write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n")

    print(json.dumps(result, indent=2, ensure_ascii=False))
    return 0 if result["status"] == "passed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
