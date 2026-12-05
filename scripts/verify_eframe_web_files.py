#!/usr/bin/env python3
"""Manually verify eframe's browser file-input and download fallback through CDP.

Requires Python's ``websockets`` module and a Chromium page with remote debugging
enabled. Use an isolated browser profile; this script opens and overwrites nothing.
It opens the supplied fixture, captures the exact Blob produced by Save As, writes
those bytes into the chosen directory, then reopens that file and checks the
editor's reported triangle count. This avoids assuming Chromium's download path is
visible in the runner's filesystem namespace.
"""

from __future__ import annotations

import argparse
import asyncio
import base64
import json
import pathlib
import re
import time
import urllib.request
from typing import Any

import websockets


class DevTools:
    def __init__(self, socket: Any) -> None:
        self.socket = socket
        self.next_id = 0
        self.events: list[dict[str, Any]] = []

    async def call(self, method: str, params: dict[str, Any] | None = None) -> dict[str, Any]:
        self.next_id += 1
        request_id = self.next_id
        await self.socket.send(json.dumps({"id": request_id, "method": method, "params": params or {}}))
        while True:
            message = json.loads(await asyncio.wait_for(self.socket.recv(), 30))
            if message.get("id") == request_id:
                if "error" in message:
                    raise RuntimeError(f"{method}: {message['error']}")
                return message.get("result", {})
            if "method" in message:
                self.events.append(message)

    async def event(self, method: str, timeout: float = 30) -> dict[str, Any]:
        deadline = time.monotonic() + timeout
        while True:
            for index, message in enumerate(self.events):
                if message["method"] == method:
                    return self.events.pop(index)["params"]
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"Timed out waiting for {method}")
            message = json.loads(await asyncio.wait_for(self.socket.recv(), remaining))
            if "method" in message:
                self.events.append(message)

    async def click(self, x: float, y: float) -> None:
        for event_type in ("mousePressed", "mouseReleased"):
            await self.call(
                "Input.dispatchMouseEvent",
                {
                    "type": event_type,
                    "x": x,
                    "y": y,
                    "button": "left",
                    "buttons": 1 if event_type == "mousePressed" else 0,
                    "clickCount": 1,
                },
            )

    async def file_menu(self, item_y: float) -> None:
        await self.click(53, 21)  # File menu in the default 1280 px wide editor.
        await asyncio.sleep(0.2)
        await self.click(100, item_y)

    async def choose_file(self, path: pathlib.Path) -> None:
        chooser = await self.event("Page.fileChooserOpened")
        await self.call(
            "DOM.setFileInputFiles",
            {"files": [str(path.resolve())], "backendNodeId": chooser["backendNodeId"]},
        )

    async def status(self) -> str:
        result = await self.call(
            "Runtime.evaluate",
            {
                "expression": 'document.getElementById("loading-status")?.textContent || ""',
                "returnByValue": True,
            },
        )
        return result.get("result", {}).get("value", "")

    async def wait_for_ready(self) -> str:
        deadline = time.monotonic() + 30
        last = ""
        while time.monotonic() < deadline:
            last = await self.status()
            if last.startswith("ready"):
                return last
            await asyncio.sleep(0.25)
        raise RuntimeError(f"Editor did not become ready; last status was {last!r}")

    async def wait_for_triangles(self, expected: int) -> str:
        deadline = time.monotonic() + 30
        last = ""
        while time.monotonic() < deadline:
            last = await self.status()
            match = re.search(r"(?:^| · )(\d+) triangles(?: ·|$)", last)
            if last.startswith("ready") and match and int(match.group(1)) == expected:
                return last
            await asyncio.sleep(0.25)
        raise RuntimeError(f"Expected exactly {expected} triangles; last status was {last!r}")


async def run(args: argparse.Namespace) -> None:
    with urllib.request.urlopen(f"{args.cdp}/json/list", timeout=5) as response:
        targets = json.load(response)
    pages = [target for target in targets if target.get("type") == "page"]
    if not pages:
        raise RuntimeError("No Chromium page target found")

    args.download_dir.mkdir(parents=True, exist_ok=True)
    async with websockets.connect(pages[0]["webSocketDebuggerUrl"], max_size=32 * 1024 * 1024) as socket:
        cdp = DevTools(socket)
        await cdp.call("Page.enable")
        await cdp.call("Runtime.enable")
        await cdp.call("DOM.enable")
        await cdp.call("Page.setInterceptFileChooserDialog", {"enabled": True})
        await cdp.call("Page.navigate", {"url": args.url})
        await cdp.wait_for_ready()
        await cdp.call("Runtime.evaluate", {"expression": "window.showOpenFilePicker=undefined;window.showSaveFilePicker=undefined"})

        # Force the documented HTML input/download fallback rather than the separate
        # File System Access API path, which needs a real browser permission surface.
        await cdp.file_menu(95)  # File > Open.
        await cdp.choose_file(args.fixture)
        opened = await cdp.wait_for_triangles(args.expected_triangles)

        # Chromium's download manager may live outside this runner's filesystem
        # namespace. Capture the app's Blob at its URL boundary so the exact bytes
        # can be checked and reopened without relying on the manager's file path.
        await cdp.call(
            "Runtime.evaluate",
            {
                "expression": """
                    window.__rysmoSavedBlob = null;
                    const originalCreateObjectURL = URL.createObjectURL.bind(URL);
                    URL.createObjectURL = (blob) => {
                        if (blob instanceof Blob) window.__rysmoSavedBlob = blob;
                        return originalCreateObjectURL(blob);
                    };
                """
            },
        )
        await cdp.file_menu(165)  # File > Save As.
        blob_result = await cdp.call(
            "Runtime.evaluate",
            {
                "expression": """
                    window.__rysmoSavedBlob
                        ? window.__rysmoSavedBlob.arrayBuffer().then(buffer => ({
                            type: window.__rysmoSavedBlob.type,
                            base64: (() => {
                                const bytes = new Uint8Array(buffer);
                                let binary = "";
                                for (let offset = 0; offset < bytes.length; offset += 0x8000) {
                                    binary += String.fromCharCode(...bytes.subarray(offset, offset + 0x8000));
                                }
                                return btoa(binary);
                            })()
                          }))
                        : null
                """,
                "awaitPromise": True,
                "returnByValue": True,
            },
        )
        blob = blob_result.get("result", {}).get("value")
        if not isinstance(blob, dict) or not isinstance(blob.get("base64"), str):
            raise RuntimeError("Save As did not create a capturable document Blob")
        saved_path = args.download_dir / "exported.rysmo"
        saved_path.write_bytes(base64.b64decode(blob["base64"], validate=True))
        saved_document = json.loads(saved_path.read_text(encoding="utf-8"))
        if not isinstance(saved_document, dict) or saved_document.get("format") is None:
            raise RuntimeError("Downloaded file is not a Rysmo document")

        await cdp.file_menu(95)  # Reopen the exact file written by Save As.
        await cdp.choose_file(saved_path)
        reopened = await cdp.wait_for_triangles(args.expected_triangles)

        print(
            json.dumps(
                {
                    "result": "passed",
                    "open_status": opened,
                    "save_as": {
                        "filename": "exported.rysmo (captured from Save As Blob)",
                        "bytes": saved_path.stat().st_size,
                    },
                    "reopened_status": reopened,
                    "download_path": str(saved_path),
                    "scope": "Chromium HTML file-input and download fallback; File System Access API not exercised",
                },
                indent=2,
            )
        )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cdp", default="http://127.0.0.1:9222", help="Chromium DevTools HTTP endpoint")
    parser.add_argument("--url", default="http://127.0.0.1:8765/?demo", help="local eframe web editor URL")
    parser.add_argument("--fixture", type=pathlib.Path, default=pathlib.Path("testdata/export-materials.rysmo"))
    parser.add_argument("--download-dir", type=pathlib.Path, default=pathlib.Path("target/eframe-web-files"))
    parser.add_argument("--expected-triangles", type=int, default=8)
    args = parser.parse_args()
    asyncio.run(run(args))


if __name__ == "__main__":
    main()
