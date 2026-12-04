"""Exercise the server's WASM cascade with a paired Station and three loopback APIs."""
import argparse
import json
import secrets
import ssl
import struct
import subprocess
import sys
import tarfile
import tempfile
import threading
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from http.cookiejar import CookieJar
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import HTTPCookieProcessor, HTTPSHandler, Request, build_opener, urlopen

from panel_pairing import certificate, free_port, start
from voice import Station, wait_for


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        stage = self.server.stage
        assert self.headers["Authorization"] == "Bearer " + self.server.key
        body = self.rfile.read(int(self.headers["Content-Length"]))
        expected = {"stt": "audio/transcriptions", "llm": "chat/completions", "tts": "audio/speech"}
        assert self.path == "/v1/" + expected[stage]
        if stage == "stt":
            assert self.headers["Content-Type"].startswith("multipart/form-data")
            wav = body.index(b"RIFF")
            assert struct.unpack_from("<HI", body, wav + 22) == (1, 16_000)
            assert b"model-stt" in body and struct.pack("<h", 1000) * 8 in body[wav:]
            response = {"text": "spoken question"}
        else:
            request = json.loads(body)
            assert request["model"] == "model-" + stage
            if stage == "tts":
                assert request["input"] == "voice answer"
                assert (request["voice"], request["speed"]) == ("test-voice", 1.25)
                streaming = self.headers.get("Accept") == "audio/pcm"
                assert streaming == self.server.expect_stream
                first = struct.pack("<h", self.server.sample) * 4800
                last = struct.pack("<h", -self.server.sample) * 4800
                self.send_response(200)
                self.send_header("Content-Type", "audio/pcm;rate=24000;channels=1")
                self.send_header("Content-Length", str(len(first) + len(last)))
                self.end_headers()
                self.wfile.write(first)
                self.wfile.flush()
                if streaming:
                    # The second half stays pending until cancelling the turn closes host HTTP.
                    self.connection.settimeout(30)
                    assert self.connection.recv(1) == b""
                    self.server.cancelled.set()
                else:
                    self.wfile.write(last)
                return
            text = request["messages"][-1]["content"]
            if text == "parallel question":
                self.server.started.set()
                assert self.server.release.wait(30)
                answer = "text answer"
            else:
                assert text == "spoken question"
                answer = "voice answer"
            response = {"choices": [{"message": {"role": "assistant", "content": answer}}]}
        data = json.dumps(response).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def check(bin_dir):
    server, speaker = (bin_dir / name for name in ("goodwin-server", "goodwin"))
    with tempfile.TemporaryDirectory() as temp, ExitStack() as stack:
        root = Path(temp)
        directory = root / "server"
        def cli(command, *args):
            return subprocess.check_output([server, command, directory, *args], text=True, timeout=10).strip()

        cli("init")
        home = cli("home", "Home")
        profile = directory / "assistants" / home
        subprocess.run([speaker, "setup", profile], check=True)
        providers = {}
        connections = {}
        for stage in ("stt", "llm", "tts"):
            http = stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), Provider))
            http.stage, http.key = stage, secrets.token_hex(16)
            threading.Thread(target=http.serve_forever, daemon=True).start()
            stack.callback(http.shutdown)
            providers[stage] = http
            connections[stage] = dict(name=stage, protocol="openai", key=http.key,
                                      base_url=f"http://127.0.0.1:{http.server_port}/v1")
        connections["router"] = dict(connections["tts"], protocol="openrouter")
        llm, tts = providers["llm"], providers["tts"]
        llm.started, llm.release, tts.cancelled = (threading.Event() for _ in range(3))

        pkg = root / "provider.tar.gz"
        subprocess.run([sys.executable, "scripts/package-plugin.py", "plugins/openai-compatible",
                        "target/wasm-plugins/openai-compatible.wasm", "wasm32", pkg], check=True)
        slot = profile / "plugins/installed/openai-compatible"
        with tarfile.open(pkg) as archive:
            archive.extractall(slot / "package", filter="data")
        (slot / "data").mkdir()
        (slot / "data/.goodwin-provider-connections.json").write_text(json.dumps({
            "revision": 1, "entries": connections}))
        path = profile / "config.json"
        config = json.loads(path.read_bytes())
        pipeline = config["settings"]["assistant"]["pipeline"]
        for capability, stage in [("transcription", "stt"), ("chat", "llm"), ("speech", "tts")]:
            pipeline[capability] = dict(provider="openai-compatible:" + stage, selection={"model": "model-" + stage})
        pipeline["speech"]["selection"]["parameters"] = {"voice": "test-voice", "speed": 1.25}
        path.write_text(json.dumps(config))

        certificate(root)
        port = free_port()
        address = f"127.0.0.1:{port}"
        start(stack, server, ["serve", directory, address, root / "cert.pem", root / "key.pem"], port)
        room = cli("room", home, "Kitchen")
        station = Station(stack, speaker, root, "Kitchen", address, home, cli("invite", home, room, "Kitchen"))
        client = build_opener(HTTPSHandler(context=ssl.create_default_context(cafile=root / "cert.pem")),
                              HTTPCookieProcessor(CookieJar()))
        def api(path, body=None):
            request = Request(f"https://{address}/api/{path}", json.dumps(body).encode() if body is not None else None,
                              {"Content-Type": "application/json"})
            with client.open(request, timeout=40) as response:
                return response.read()

        password = secrets.token_urlsafe(16)
        def denied(path, status):
            try:
                api(path, {"text": "parallel question"})
            except HTTPError as error:
                assert error.code == status
            else:
                raise AssertionError(f"Chat accepted request to {path}")

        denied(f"homes/{home}/chat", 401)
        api("setup", {"password": password, "confirmation": password})
        denied("homes/unknown/chat", 403)
        other = cli("home", "Work")
        denied(f"homes/{other}/chat", 503)
        assert not json.loads(api(f"homes/{other}"))["assistantConfigured"]
        for number, (connection, enabled) in enumerate([("router", True), ("tts", False), ("tts", True)], 1):
            pipeline["speech"]["provider"] = "openai-compatible:" + connection
            pipeline["speech_streaming"] = enabled
            path.write_text(json.dumps(config))
            tts.sample = number * 300
            tts.expect_stream = connection == "tts" and enabled
            turn = station.api("test", {"mode": "manual"})["request_id"]
            station.say(500)
            wait_for(lambda: station.heard(tts.sample), "reply PCM on the originating Station")
            if tts.expect_stream:
                with ThreadPoolExecutor(1) as pool:
                    reply = pool.submit(api, f"homes/{home}/chat", {"text": "parallel question"})
                    try:
                        assert llm.started.wait(15), "text request blocked by voice"
                        cancel = Request(f"http://127.0.0.1:{station.port}/api/voice/cancel",
                                         json.dumps({"request_id": turn}).encode(), {"Content-Type": "application/json"})
                        with urlopen(cancel, timeout=5) as response:
                            assert response.status == 202
                        assert tts.cancelled.wait(15), "cancelled voice request still owns provider HTTP"
                    finally:
                        llm.release.set()
                    assert json.loads(reply.result()) == {"text": "text answer"}
                assert not station.heard(-tts.sample)
            else:
                wait_for(lambda: station.heard(-tts.sample), "complete buffered reply")
            wait_for(lambda: station.api("state")["active"] is None, "completion")
        details = json.loads(api(f"homes/{home}"))
        assert details["assistantConfigured"]
        public = json.dumps([station.api("state"), station.api("home-server"), cli("devices", home), details])
        for http in providers.values():
            assert http.key not in public
        print("PASS per-stage routing, buffered and incremental PCM, chat survives voice cancellation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin-dir", type=Path, default=Path("target/debug"))
    check(parser.parse_args().bin_dir)
