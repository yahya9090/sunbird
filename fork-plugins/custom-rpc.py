#!/usr/bin/env python3
"""Standalone CustomRPC client for Discord / Sunbird (discord-phoenix) on Linux.

Speaks Discord's local IPC protocol directly over `$XDG_RUNTIME_DIR/discord-ipc-N`
(no runtime hooks, zero upstream sync conflicts).

Usage:
  ./custom-rpc.py --app-id <CLIENT_ID> --details "Working" --state "In Sunbird"
  ./custom-rpc.py --config ~/.config/sunbird-custom-rpc.json
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import socket
import struct
import sys
import time
from pathlib import Path
from typing import Any

OP_HANDSHAKE, OP_FRAME, OP_CLOSE, OP_PING, OP_PONG = range(5)


def ipc_candidates() -> list[Path]:
    dirs: list[Path] = []
    for env in ("XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"):
        val = os.environ.get(env)
        if val:
            dirs.append(Path(val))
    dirs.append(Path(f"/run/user/{os.getuid()}"))
    dirs.append(Path("/tmp"))

    seen: set[Path] = set()
    out: list[Path] = []
    for base in dirs:
        for sub in (base, base / "app/com.discordapp.Discord", base / "snap.discord"):
            for i in range(10):
                p = sub / f"discord-ipc-{i}"
                if p not in seen and p.exists():
                    seen.add(p)
                    out.append(p)
    return out


def send_frame(sock: socket.socket, op: int, payload: dict[str, Any]) -> None:
    raw = json.dumps(payload, separators=(",", ":")).encode("utf-8")
    sock.sendall(struct.pack("<II", op, len(raw)) + raw)


def recv_frame(sock: socket.socket) -> tuple[int, dict[str, Any]]:
    header = b""
    while len(header) < 8:
        chunk = sock.recv(8 - len(header))
        if not chunk:
            raise ConnectionError("IPC socket closed")
        header += chunk
    op, length = struct.unpack("<II", header)
    body = b""
    while len(body) < length:
        chunk = sock.recv(length - len(body))
        if not chunk:
            raise ConnectionError("IPC socket closed mid-frame")
        body += chunk
    return op, json.loads(body.decode("utf-8"))


def build_activity(cfg: dict[str, Any]) -> dict[str, Any]:
    act: dict[str, Any] = {}
    for key in ("details", "state", "name"):
        if cfg.get(key):
            act[key] = str(cfg[key])
    if cfg.get("show_timestamp", True):
        act["timestamps"] = {"start": int(cfg.get("start_timestamp") or time.time())}
    assets: dict[str, str] = {}
    for k in ("large_image", "large_text", "small_image", "small_text"):
        if cfg.get(k):
            assets[k] = str(cfg[k])
    if assets:
        act["assets"] = assets
    if isinstance(cfg.get("buttons"), list) and cfg["buttons"]:
        act["buttons"] = [
            {"label": str(b["label"]), "url": str(b["url"])}
            for b in cfg["buttons"][:2]
            if b.get("label") and b.get("url")
        ]
    return act


def load_config(args: argparse.Namespace) -> dict[str, Any]:
    if args.config:
        return json.loads(Path(args.config).expanduser().read_text(encoding="utf-8"))
    return {
        "app_id": args.app_id,
        "details": args.details,
        "state": args.state,
        "large_image": args.large_image,
        "large_text": args.large_text,
        "small_image": args.small_image,
        "small_text": args.small_text,
        "show_timestamp": not args.no_timestamp,
        "buttons": [],
    }


def main() -> int:
    ap = argparse.ArgumentParser(description="Sunbird CustomRPC via Discord local IPC")
    ap.add_argument("--config", help="Path to JSON config file")
    ap.add_argument("--app-id", default="", help="Discord Application ID")
    ap.add_argument("--details", default="", help="Activity details line")
    ap.add_argument("--state", default="", help="Activity state line")
    ap.add_argument("--large-image", default="", help="Large image asset key")
    ap.add_argument("--large-text", default="", help="Large image tooltip text")
    ap.add_argument("--small-image", default="", help="Small image asset key")
    ap.add_argument("--small-text", default="", help="Small image tooltip text")
    ap.add_argument("--no-timestamp", action="store_true", help="Disable elapsed timestamp")
    args = ap.parse_args()

    cfg = load_config(args)
    app_id = str(cfg.get("app_id", "")).strip()
    if not app_id.isdigit():
        print("Error: valid numeric --app-id (or config 'app_id') is required.", file=sys.stderr)
        return 2

    running = True

    def stop(_sig: int, _frame: Any) -> None:
        nonlocal running
        running = False

    signal.signal(signal.SIGINT, stop)
    signal.signal(signal.SIGTERM, stop)

    while running:
        paths = ipc_candidates()
        if not paths:
            print("No discord-ipc-* socket found; retrying in 5s...", file=sys.stderr)
            time.sleep(5)
            continue

        sock: socket.socket | None = None
        try:
            sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            sock.settimeout(10)
            sock.connect(str(paths[0]))
            send_frame(sock, OP_HANDSHAKE, {"v": 1, "client_id": app_id})
            _op, ready = recv_frame(sock)
            print(f"Connected to {paths[0]} ({ready.get('evt', 'READY')})", flush=True)

            send_frame(
                sock,
                OP_FRAME,
                {
                    "cmd": "SET_ACTIVITY",
                    "args": {"pid": os.getpid(), "activity": build_activity(cfg)},
                    "nonce": f"customrpc-{int(time.time() * 1000)}",
                },
            )
            _op, reply = recv_frame(sock)
            print(f"Activity set: {reply.get('evt') or 'OK'}", flush=True)

            sock.settimeout(5)
            while running:
                try:
                    op, payload = recv_frame(sock)
                    if op == OP_PING:
                        send_frame(sock, OP_PONG, payload)
                except socket.timeout:
                    continue
        except (OSError, ConnectionError, ValueError) as err:
            if running:
                print(f"IPC disconnected ({err}); retrying in 5s...", file=sys.stderr)
                time.sleep(5)
        finally:
            if sock is not None:
                try:
                    send_frame(
                        sock,
                        OP_FRAME,
                        {
                            "cmd": "SET_ACTIVITY",
                            "args": {"pid": os.getpid(), "activity": None},
                            "nonce": f"customrpc-clear-{int(time.time() * 1000)}",
                        },
                    )
                except OSError:
                    pass
                sock.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
