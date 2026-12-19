#!/usr/bin/env python3
"""End-to-end UAT / QA / QC test suite for gemini-tts-rs.

Runs against the real compiled Rust binary using an isolated temp data dir,
an isolated macOS Keychain service name, and a local mock Gemini v1beta server.
"""
import base64
import http.server
import json
import math
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

BINARY = os.path.abspath(
    os.path.join(os.path.dirname(__file__), "..", "target", "release", "gemini-tts-rs")
)
KEYCHAIN_SVC = "gemini-tts-rs-uat-test"
KEYCHAIN_ACC = "gemini-api-key"
KEYCHAIN_ACC_2 = "gemini-api-key-2"

captured_requests = []


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def make_pcm_sine(duration_s=0.25, rate=24000, freq=440.0) -> bytes:
    n = int(duration_s * rate)
    frames = [int(12000 * math.sin(2 * math.pi * freq * i / rate)) for i in range(n)]
    return struct.pack("<" + "h" * n, *frames)


def wrap_wav(pcm: bytes, rate=24000, ch=1) -> bytes:
    bits = 16
    byte_rate = rate * ch * (bits // 8)
    block_align = ch * (bits // 8)
    header = struct.pack(
        "<4sI4s4sIHHIIHH4sI",
        b"RIFF",
        36 + len(pcm),
        b"WAVE",
        b"fmt ",
        16,
        1,
        ch,
        rate,
        byte_rate,
        block_align,
        bits,
        b"data",
        len(pcm),
    )
    return header + pcm


class MockGeminiHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        return

    def _send_json(self, code: int, obj: dict):
        data = json.dumps(obj).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        captured_requests.append(("GET", self.path, None))
        if self.path.startswith("/v1beta/models"):
            self._send_json(
                200,
                {
                    "models": [
                        {"name": "models/gemini-2.5-flash", "displayName": "Gemini 2.5 Flash"},
                        {
                            "name": "models/gemini-3.8-flash-tts",
                            "displayName": "Gemini 3.8 Flash TTS",
                            "description": "High-expressiveness TTS",
                        },
                        {
                            "name": "models/gemini-3.8-flash-lite-tts",
                            "displayName": "Gemini 3.8 Flash-Lite TTS",
                            "description": "Fast batch TTS",
                        },
                    ]
                },
            )
            return
        self._send_json(404, {"error": {"code": 404, "message": "Not found"}})

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(length).decode("utf-8"))
        captured_requests.append(("POST", self.path, body))
        if ":generateContent" in self.path:
            if "key=RATE_LIMITED_KEY" in self.path:
                self._send_json(429, {"error": {"code": 429, "message": "Quota exceeded"}})
                return
            pcm = make_pcm_sine()
            sc = body.get("generationConfig", {}).get("speechConfig", {})
            if "multiSpeakerVoiceConfig" in sc:
                # Return headerless raw PCM to verify auto WAV wrapping
                payload = {
                    "candidates": [
                        {
                            "content": {
                                "parts": [
                                    {
                                        "inlineData": {
                                            "mimeType": "audio/l16;rate=24000",
                                            "data": base64.b64encode(pcm).decode("ascii"),
                                        }
                                    }
                                ]
                            }
                        }
                    ]
                }
            else:
                wav = wrap_wav(pcm)
                payload = {
                    "candidates": [
                        {
                            "content": {
                                "parts": [
                                    {
                                        "inlineData": {
                                            "mimeType": "audio/wav",
                                            "data": base64.b64encode(wav).decode("ascii"),
                                        }
                                    }
                                ]
                            }
                        }
                    ]
                }
            self._send_json(200, payload)
            return
        self._send_json(404, {"error": {"code": 404, "message": "Not found"}})


def http_req(url: str, method="GET", body=None):
    headers = {}
    data = None
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=10) as resp:
            return resp.status, dict(resp.headers), resp.read()
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers), e.read()


def wait_ready(base: str, timeout=8.0):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            code, _, _ = http_req(f"{base}/api/health")
            if code == 200:
                return
        except Exception:
            pass
        time.sleep(0.15)
    raise RuntimeError("Server did not become ready in time")


def cleanup_keychain():
    for acc in (KEYCHAIN_ACC, KEYCHAIN_ACC_2):
        subprocess.run(
            ["/usr/bin/security", "delete-generic-password", "-s", KEYCHAIN_SVC, "-a", acc],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )


def run_check(results: list, name: str, fn):
    try:
        fn()
        results.append((name, True, ""))
        print(f"PASS  {name}")
    except Exception as e:
        results.append((name, False, str(e)))
        print(f"FAIL  {name}: {e}")


def main():
    if not os.path.exists(BINARY):
        print(f"Binary not found: {BINARY}")
        sys.exit(2)

    cleanup_keychain()
    tmp = tempfile.mkdtemp(prefix="gemini-tts-uat-")
    mock_port = free_port()
    app_port = free_port()
    mock_srv = http.server.ThreadingHTTPServer(("127.0.0.1", mock_port), MockGeminiHandler)
    mock_thread = threading.Thread(target=mock_srv.serve_forever, daemon=True)
    mock_thread.start()

    env = os.environ.copy()
    env.update(
        {
            "GEMINI_TTS_DATA_DIR": os.path.join(tmp, "data"),
            "GEMINI_TTS_OUTPUT_DIR": os.path.join(tmp, "out"),
            "GEMINI_TTS_KEYCHAIN_SERVICE": KEYCHAIN_SVC,
            "GEMINI_API_BASE": f"http://127.0.0.1:{mock_port}/v1beta",
            "NO_OPEN": "1",
        }
    )

    proc = subprocess.Popen(
        [BINARY, "--port", str(app_port), "--no-open"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )

    base = f"http://127.0.0.1:{app_port}"
    results = []
    created_ids = []

    try:
        wait_ready(base)

        def t_ui_served():
            code, hdrs, body = http_req(f"{base}/")
            html = body.decode("utf-8")
            assert code == 200, f"HTTP {code}"
            assert "#f6f4ef" in html, "Warm light background token missing"
            assert "Generate speech" in html, "Generate button missing"
            assert "API Key" in html, "API key button missing"
            assert "Multi-speaker" in html, "Multi-speaker toggle missing"
            assert "waveformSvg" in html, "Waveform SVG missing"

        def t_health():
            code, _, body = http_req(f"{base}/api/health")
            data = json.loads(body)
            assert code == 200 and data["ok"] is True

        def t_bootstrap_unconfigured():
            code, _, body = http_req(f"{base}/api/bootstrap")
            data = json.loads(body)
            assert code == 200
            assert len(data["models"]) >= 2
            assert len(data["voices"]) >= 8
            assert len(data["languages"]) >= 10
            assert len(data["vocal_tags"]) >= 7
            assert data["key_status"]["configured"] is False
            assert data["history"] == []

        def t_generate_without_key_401():
            code, _, body = http_req(
                f"{base}/api/generate",
                method="POST",
                body={
                    "model": "gemini-3.8-flash-tts",
                    "mode": "single",
                    "text": "Halo",
                    "voice": "Kore",
                },
            )
            assert code == 401, f"Expected 401, got {code}: {body}"

        def t_save_key_to_keychain():
            test_key = "AIzaSyUATTestKey1234567890"
            code, _, body = http_req(
                f"{base}/api/key",
                method="POST",
                body={"api_key": test_key},
            )
            data = json.loads(body)
            assert code == 200
            assert data["configured"] is True
            assert data["masked"] == "AIza••••••••7890", f"Bad mask: {data['masked']}"
            assert test_key not in body.decode("utf-8"), "Raw key leaked in API response!"
            sec = subprocess.run(
                [
                    "/usr/bin/security",
                    "find-generic-password",
                    "-s",
                    KEYCHAIN_SVC,
                    "-a",
                    KEYCHAIN_ACC,
                    "-w",
                ],
                capture_output=True,
                text=True,
            )
            assert sec.returncode == 0 and sec.stdout.strip() == test_key, "Keychain read mismatch"

        def t_refresh_models_from_api():
            code, _, body = http_req(f"{base}/api/models?refresh=1")
            data = json.loads(body)
            assert code == 200 and data["refreshed"] is True
            ids = [m["id"] for m in data["models"]]
            assert ids == ["gemini-3.8-flash-tts", "gemini-3.8-flash-lite-tts"], f"Unexpected models: {ids}"

        def t_validation_errors():
            c1, _, _ = http_req(
                f"{base}/api/generate",
                method="POST",
                body={"model": "gemini-3.8-flash-tts", "mode": "single", "text": "   ", "voice": "Kore"},
            )
            assert c1 == 400, f"Expected 400 for blank text, got {c1}"
            c2, _, _ = http_req(
                f"{base}/api/generate",
                method="POST",
                body={
                    "model": "gemini-3.8-flash-tts",
                    "mode": "single",
                    "text": "Halo",
                    "voice": "Kore",
                    "temperature": 3.0,
                },
            )
            assert c2 == 400, f"Expected 400 for bad temperature, got {c2}"

        def t_generate_single_speaker():
            code, _, body = http_req(
                f"{base}/api/generate",
                method="POST",
                body={
                    "model": "gemini-3.8-flash-tts",
                    "mode": "single",
                    "title": "52 Mappadendang VO",
                    "style_instructions": "Narator dokumenter hangat",
                    "text": "Di tanah Bugis, suara lesung beradu. <short pause> Mappadendang adalah syukur.",
                    "voice": "Kore",
                    "language_code": "id-ID",
                    "temperature": 0.9,
                    "output_format": "audio/wav",
                    "seed": 7,
                },
            )
            assert code == 201, f"Expected 201, got {code}: {body}"
            item = json.loads(body)
            created_ids.append(item["id"])
            assert os.path.exists(item["file_path"]), "WAV file not written"
            assert item["duration_secs"] > 0.1
            last = [r for r in captured_requests if r[0] == "POST"][-1][2]
            assert "systemInstruction" not in last
            assert "Narator" not in last["contents"][0]["parts"][0]["text"]
            assert last["generationConfig"]["seed"] == 7

        def t_generate_multi_speaker_pcm_wrapped():
            code, _, body = http_req(
                f"{base}/api/generate",
                method="POST",
                body={
                    "model": "gemini-3.8-flash-tts",
                    "mode": "multi",
                    "title": "Intro Podcast",
                    "turns": [
                        {"speaker": "Speaker 1", "voice": "Kore", "text": "Selamat malam!"},
                        {"speaker": "Speaker 2", "voice": "Charon", "text": "Halo semua!"},
                    ],
                    "output_format": "audio/l16",
                },
            )
            assert code == 201, f"Expected 201, got {code}: {body}"
            item = json.loads(body)
            created_ids.append(item["id"])
            with open(item["file_path"], "rb") as f:
                head = f.read(12)
            assert head[:4] == b"RIFF" and head[8:12] == b"WAVE", f"Expected WAV header, got {head!r}"

        def t_stream_and_download_audio():
            aid = created_ids[0]
            code, hdrs, data = http_req(f"{base}/api/audio/{aid}")
            assert code == 200 and data[:4] == b"RIFF" and data[8:12] == b"WAVE"
            assert "audio/wav" in hdrs.get("Content-Type", hdrs.get("content-type", ""))
            c2, h2, d2 = http_req(f"{base}/api/audio/{aid}/download")
            disp = h2.get("Content-Disposition", h2.get("content-disposition", ""))
            assert c2 == 200 and "attachment" in disp and len(d2) == len(data)

        def t_history_and_delete():
            code, _, body = http_req(f"{base}/api/history")
            items = json.loads(body)["items"]
            assert code == 200 and len(items) == 2
            target = items[0]
            c2, _, _ = http_req(f"{base}/api/history/{target['id']}", method="DELETE")
            assert c2 == 200
            assert not os.path.exists(target["file_path"]), "Deleted audio file still exists!"
            c3, _, b3 = http_req(f"{base}/api/history")
            assert c3 == 200 and len(json.loads(b3)["items"]) == 1

        def t_fallback_key_on_429():
            c0, _, b0 = http_req(
                f"{base}/api/key",
                method="POST",
                body={
                    "api_key": "RATE_LIMITED_KEY",
                    "fallback_api_key": "AIzaSyFallbackGoodKey9999",
                },
            )
            d0 = json.loads(b0)
            assert c0 == 200 and d0["configured"] is True and d0["fallback_configured"] is True
            assert d0["fallback_masked"] == "AIza••••••••9999"

            code, _, body = http_req(
                f"{base}/api/generate",
                method="POST",
                body={
                    "model": "gemini-3.8-flash-tts",
                    "mode": "single",
                    "title": "Fallback Test",
                    "text": "Halo fallback!",
                    "voice": "Kore",
                },
            )
            assert code == 201, f"Expected 201 via fallback, got {code}: {body}"
            item = json.loads(body)
            assert item["used_key"] == "Fallback", f"Expected used_key=Fallback, got {item}"
            c_del, _, b_del = http_req(f"{base}/api/key?slot=2", method="DELETE")
            assert c_del == 200 and json.loads(b_del)["fallback_configured"] is False

        def t_delete_key():
            code, _, body = http_req(f"{base}/api/key?slot=all", method="DELETE")
            data = json.loads(body)
            assert code == 200 and data["configured"] is False and data["fallback_configured"] is False

        def t_custom_output_dir_and_logs():
            custom_dir = os.path.join(tmp, "custom_out")
            code, _, body = http_req(
                f"{base}/api/key",
                method="POST",
                body={"output_dir": custom_dir},
            )
            data = json.loads(body)
            assert code == 200 and data["output_dir"] == custom_dir
            assert os.path.isdir(custom_dir), "Custom output_dir not created"
            c2, _, b2 = http_req(f"{base}/api/logs")
            logs = json.loads(b2)["items"]
            assert c2 == 200 and len(logs) >= 3, f"Expected SQLite logs, got {len(logs)}"
            actions = {l["action"] for l in logs}
            assert "generate" in actions and "save_config" in actions, f"Missing log actions: {actions}"
            db_path = os.path.join(tmp, "data", "gemini-tts.db")
            assert os.path.exists(db_path), "SQLite DB file not created"

        tests = [
            ("UI serves warm-light studio HTML", t_ui_served),
            ("Health endpoint", t_health),
            ("Bootstrap unconfigured state", t_bootstrap_unconfigured),
            ("Reject generate without API key (401)", t_generate_without_key_401),
            ("Save API key to real macOS Keychain (masked)", t_save_key_to_keychain),
            ("Refresh TTS models from Gemini API", t_refresh_models_from_api),
            ("Request validation (400 errors)", t_validation_errors),
            ("Generate Single Speaker WAV + separate style", t_generate_single_speaker),
            ("Generate Multi-Speaker + auto-wrap raw PCM to WAV", t_generate_multi_speaker_pcm_wrapped),
            ("Stream & download WAV endpoints", t_stream_and_download_audio),
            ("History list & delete removes file", t_history_and_delete),
            ("Custom output folder & SQLite logs tracking", t_custom_output_dir_and_logs),
            ("Automatic fallback to Account 2 key on 429", t_fallback_key_on_429),
            ("Delete API key from macOS Keychain", t_delete_key),
        ]
        for name, fn in tests:
            run_check(results, name, fn)

    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except Exception:
            proc.kill()
        mock_srv.shutdown()
        cleanup_keychain()
        shutil.rmtree(tmp, ignore_errors=True)

    passed = sum(1 for _, ok, _ in results if ok)
    total = len(results)
    print(f"\nUAT Summary: {passed}/{total} passed")
    sys.exit(0 if passed == total else 1)


if __name__ == "__main__":
    main()
