"""Install packaged Goodwin in a disposable KUYASE guest and verify a spoken reply."""

import argparse
from email import policy
from email.parser import BytesParser
import gzip
from http.cookiejar import CookieJar
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import math
import os
from pathlib import Path
import secrets
import shutil
import socket
import struct
import subprocess
import threading
import time
from urllib.error import HTTPError, URLError
from urllib.request import build_opener, HTTPCookieProcessor, ProxyHandler, Request
import wave


TRANSCRIPT = "What sound is this?"
ANSWER = "This is the KUYASE test reply."
REPLY_TONES = (750, 1250)
PROFILES = {
    # Panel device, indicator surfaces, sysfs ring prefix and pixel count.
    "bergamot": ("mini3", ["logo", "clock"], None, 0),
    "pickle": ("mini3pro", ["ring", "logo", "clock"], None, 16),
    "yandexmicro": ("lite", ["ring"], "micro", 3),
    "yandexmini": ("mini1", [], None, 0),
    "yandexmini2": ("mini2", ["ring", "clock"], "mini2", 6),
    "yandexmini2nc": ("mini2nc", ["ring"], "mini2", 6),
    "plum": ("lite2", ["ring", "clock"], "plum", 3),
    "plumnc": ("lite2nc", ["ring"], "plum", 3),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def tone_fraction(samples, radians):
    # Goertzel power normalized to the total energy of a real mono signal.
    energy = sum(x * x for x in samples)
    if not energy:
        return 0
    coeff = 2 * math.cos(radians)
    a = b = 0.0
    for x in samples:
        a, b = x + coeff * a - b, a
    return 2 * (a * a + b * b - coeff * a * b) / (len(samples) * energy)


def check_recording(content_type, body):
    form = BytesParser(policy=policy.default).parsebytes(
        b"Content-Type: " + content_type.encode() + b"\r\n\r\n" + body)
    fields = {p.get_param("name", header="content-disposition"): p.get_payload(decode=True)
              for p in form.iter_parts()}
    require(fields["model"] == b"fixture-stt", "unexpected transcription model")
    with wave.open(io.BytesIO(fields["file"])) as wav:
        require((wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) == (16000, 1, 2),
                "expected 16 kHz mono PCM from the Station")
        frames = wav.getnframes()
        samples = struct.unpack(f"<{frames}h", wav.readframes(frames))
    # KUYASE's virtual mic synthesizes three fixed oscillators per sample. Verify
    # the two dominant frequencies and burst level, excluding silence and idle noise.
    matches = 0
    for offset in range(0, frames - 319, 320):
        window = samples[offset:offset + 320]
        if (max(window) > 1000 and tone_fraction(window, 0.42) > 0.45
                and tone_fraction(window, 1.13) > 0.12):
            matches += 1
    require(matches >= 6, "STT did not receive the virtual microphone burst")
    return matches * 20


def reply_pcm():
    return b"".join(struct.pack("<h", round(12000 * math.sin(math.tau * hz * i / 24000)))
                    for hz in REPLY_TONES for i in range(12000))


class Fixture(BaseHTTPRequestHandler):
    def do_POST(self):
        try:
            length = int(self.headers["Content-Length"])
            require(0 < length < 1024 * 1024, "unexpected provider request length")
            body = self.rfile.read(length)
            kind = "application/json"
            if self.path == "/v1/audio/transcriptions":
                self.server.burst_ms = check_recording(self.headers["Content-Type"], body)
                data = json.dumps({"text": TRANSCRIPT}).encode()
            elif self.path == "/v1/chat/completions":
                chat = json.loads(body)
                require(chat["model"] == "fixture-chat" and
                        chat["messages"][-1] == {"role": "user", "content": TRANSCRIPT},
                        "chat did not receive the fixture transcript")
                data = json.dumps({"choices": [{"message": {"role": "assistant", "content": ANSWER}}]}).encode()
            elif self.path == "/v1/audio/speech":
                speech = json.loads(body)
                require(speech["input"] == ANSWER and speech["model"] == "fixture-tts"
                        and speech["response_format"] == "pcm", "unexpected speech request")
                kind, data = "audio/pcm", reply_pcm()
            else:
                raise ValueError("unexpected provider path")
            self.server.calls.append(self.path)
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except Exception as error:
            self.server.failure = f"{self.path}: {error}"
            self.send_error(400)


class Panel:
    def __init__(self, port):
        self.url = f"http://127.0.0.1:{port}"
        self.client = build_opener(ProxyHandler({}), HTTPCookieProcessor(CookieJar()))

    def request(self, path, method="GET", body=None):
        mime = "application/json"
        if isinstance(body, bytes):
            mime = "application/gzip"
        elif body is not None:
            body = json.dumps(body).encode()
        req = Request(self.url + path, method=method, data=body, headers={"Content-Type": mime})
        try:
            with self.client.open(req, timeout=30) as response:
                data = response.read()
                if response.headers.get("Content-Encoding") == "gzip":
                    data = gzip.decompress(data)
                return json.loads(data) if data and path != "/" else data
        except HTTPError as error:
            raise RuntimeError(f"{method} {path}: HTTP {error.code} {error.read()[:256]!r}") from error


def wait_for(check, description, timeout=45):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            value = check()
        except (URLError, ConnectionError):
            value = None
        if value:
            return value
        time.sleep(0.15)
    raise TimeoutError(description)


def bridge_packet(stream):
    header = stream.read(5)
    if len(header) != 5:
        raise EOFError("KUYASE bridge closed")
    kind, length = struct.unpack("<BI", header)
    require(length <= 16 * 1024 * 1024, "invalid bridge frame")
    payload = stream.read(length)
    require(len(payload) == length, "truncated bridge frame")
    return kind, payload


def mic_level(sock, stream, level):
    data = json.dumps({"SetSensor": {"mic_rms": level, "doa_angle": 0}}).encode()
    sock.sendall(struct.pack("<BI", 1, len(data)) + data)
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        kind, payload = bridge_packet(stream)
        if kind == 3:
            require(json.loads(payload)["ok"], "bridge rejected microphone level")
            return
    raise TimeoutError("KUYASE did not acknowledge the microphone level")


def verify_output(stream, provider, panel, request_id, read_speaking_ring=None):
    # The bridge emits stereo S16LE at 48 kHz. Require both TTS tones in order.
    pending = bytearray()
    index = consecutive = 0
    deadline = time.monotonic() + 50
    next_poll = 0
    speaking_ring = None
    while time.monotonic() < deadline:
        if time.monotonic() >= next_poll:
            require(not provider.failure, provider.failure)
            state = panel.request("/api/state")
            active = state["active"]
            if (read_speaking_ring and speaking_ring is None and active
                    and active["request_id"] == request_id and active["stage"] == "playing"):
                speaking_ring = read_speaking_ring()
            report = state["last_voice_test"]
            if report and report["request_id"] == request_id:
                require(not report["error"], f"voice request failed: {report['error']}")
                if index == len(REPLY_TONES):
                    require(report["answer"] == ANSWER and report["transcript"] == TRANSCRIPT,
                            "panel reported a different voice result")
                    require(not read_speaking_ring or speaking_ring is not None,
                            "ring did not show the speaking scene during playback")
                    return report, speaking_ring
            next_poll = time.monotonic() + (0.1 if read_speaking_ring and speaking_ring is None else 0.5)
        kind, payload = bridge_packet(stream)
        if kind != 2 or index == len(REPLY_TONES):
            continue
        pending.extend(payload)
        while len(pending) >= 3840 and index < len(REPLY_TONES):
            window = struct.unpack("<1920h", pending[:3840])[::2]
            del pending[:3840]
            power = tone_fraction(window, math.tau * REPLY_TONES[index] / 48000)
            consecutive = consecutive + 1 if max(window) > 10 and power > 0.6 else 0
            if consecutive >= 5:
                index += 1
                consecutive = 0
    raise TimeoutError(f"received {index} of {len(REPLY_TONES)} reply tones; provider calls {provider.calls}")


def prepare_clock(guest, prefix):
    # Give the emulated display a visible 12:34 frame to restore.
    clock_root = f"/sys/class/leds/{prefix}:white:clock"
    letters, first_digit = "ABCDEFG", 1
    symbols = ["DEGREE", "PLUS1", "PLUS2", "MINUS"]
    lit_symbols = ()
    if prefix in ("plum", "pickle"):
        # Use canonical segment names when available, independent of the driver's choice.
        if guest("shell", f"test -d {clock_root}-a4 && echo yes || echo no") == "yes":
            clock_root += "-"
            letters = "abcdefg"
            symbols = ["deg", "p3", "q3", "m1"]
            lit_symbols = ("p3", "q3")
            if prefix == "plum":
                symbols += ["h1", "h2", "l1", "l2"]
                lit_symbols += ("h1", "l1")
        else:
            first_digit = 0
            symbols = ["DEGREE", "DH", "DL", "DM"]
            lit_symbols = ("DH", "DL")
            if prefix == "plum":
                symbols += ["H0", "H1", "H2", "H3"]
                lit_symbols += ("H0", "H2")
    digits = ["BC", "ABDEG", "ABCDG", "BCFG"]
    pattern = {f"{letter}{digit}": letter.upper() in active
               for digit, active in enumerate(digits, first_digit) for letter in letters}
    pattern.update((symbol, symbol in lit_symbols) for symbol in symbols)
    clock = [f"{clock_root}{name}/brightness" for name in pattern]
    guest("shell", " && ".join(f"echo {64 if lit else 0} > {path}" for lit, path in zip(pattern.values(), clock)))
    return clock


def pickle_lights(guest):
    clock = prepare_clock(guest, "pickle")
    # Distinct native patterns catch a swapped restore even if both surfaces start dark.
    for device, pixels, bgr in (("fb0", 16, r"\001\002\003"), ("fb1", 6, r"\004\005\006")):
        guest("shell", f"printf '{bgr * pixels}' | dd of=/dev/{device} bs=1 conv=notrunc 2>/dev/null")

    def sample():
        data = guest("shell", "od -An -v -tu1 -N48 /dev/fb0 && od -An -v -tu1 -N18 /dev/fb1 && cat "
                     + " ".join(clock))
        frame = list(map(int, data.split()))
        # The guest emulates sysfs with regular files. A read can race a clock segment rewrite.
        return frame if len(frame) == 48 + 18 + 32 else None

    return lambda: wait_for(sample, "incomplete Mini 3 Pro indicator frame", timeout=2)


def sysfs_lights(guest, prefix, pixels, with_clock):
    root = f"/sys/class/leds/{prefix}:"
    first = 0 if guest("shell", f"test -e {root}red:ring0/brightness && echo zero || echo one") == "zero" else 1
    ring = [f"{root}{color}:ring{i}/brightness" for i in range(first, first + pixels) for color in ("blue", "green", "red")]
    clock = prepare_clock(guest, prefix) if with_clock else []

    def read():
        return [int(value) for value in guest("shell", "cat " + " ".join(ring + clock)).split()]

    def triggers():
        paths = [path.replace("/brightness", "/trigger") for path in ring]
        lines = guest("shell", "cat " + " ".join(paths)).splitlines()
        return [next((t[1:-1] for t in line.split() if t.startswith("[")), line.strip()) for line in lines]

    return read, triggers


def run(args, artifacts):
    def stage(name):
        print(name, flush=True)
        (artifacts / "stage.txt").write_text(name + "\n", encoding="utf-8")

    serial = os.environ["ANDROID_SERIAL"]
    board = os.environ["GOODWIN_KUYASE_BOARD"]
    adb = [shutil.which("adb"), "-s", serial]

    def guest(*command):
        return subprocess.check_output(adb + list(command), text=True, timeout=35).strip()

    stage("install")
    require(serial.startswith("127.0.0.1:") and guest("shell", "hostname") == f"qemu-{board}",
            "expected the isolated KUYASE guest")
    with (artifacts / "installer.log").open("wb") as log:
        subprocess.run([args.installer, "install", serial, "--adb", adb[0], "--package", args.station,
                        "--model", "goodwin-micro-int8", "--model-dir", args.model_dir],
                       check=True, stdout=log, stderr=subprocess.STDOUT)
    stage("panel setup")
    panel = Panel(int(guest("forward", "tcp:0", "tcp:8787")))
    capabilities = panel.request("/api/capabilities")
    device, indicators, ring_prefix, pixels = PROFILES[board]
    require((capabilities["device"], capabilities["indicators"]) == (device, indicators),
            f"unexpected {board} hardware profile: {capabilities}")
    require(set(capabilities["wake_runtimes"]) == {
        "livekit-v2-standard-onnx", "livekit-v2-micro-onnx", "livekit-v2-micro-tflite"
    }, "unexpected release wake runtimes")
    require(b"<html" in panel.request("/").lower(), "missing panel HTML")
    require(panel.request("/api/access")["setup_required"], "expected a fresh installation")
    password = secrets.token_urlsafe(24)
    panel.request("/api/setup", "POST", {"password": password, "confirmation": password})
    require(panel.request("/api/core-update")["supported"], "managed Station profile cannot update")
    stage("configure provider")
    panel.request("/api/plugin-packages", "POST", args.plugin.read_bytes())
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as provider:
        provider.calls = []
        provider.failure = None
        threading.Thread(target=provider.serve_forever, daemon=True).start()
        try:
            # QEMU user networking maps 10.0.2.2 to the host loopback interface.
            connection = panel.request("/api/plugin-connections/openai-compatible", "PUT", {
                "name": "KUYASE", "protocol": "openai", "baseUrl": f"http://10.0.2.2:{provider.server_port}/v1"})
            provider_id = next(c["providerId"] for c in connection["connections"] if c["id"] == connection["id"])
            settings = panel.request("/api/state")["settings"]
            settings.update(listening=False, transcription_gain=1.0)
            pipeline = settings["assistant"]["pipeline"]
            pipeline["speech_streaming"] = False
            for name, model in (("transcription", "fixture-stt"), ("chat", "fixture-chat"), ("speech", "fixture-tts")):
                pipeline[name] = {"provider": provider_id, "selection": {"model": model}}
            panel.request("/api/settings", "PUT", {"settings": settings})
            stage("update with the installed wake model")
            model_path = "/data/opt/etc/goodwin/wake-model.json"
            selection = guest("shell", "sha256sum", model_path)
            with (artifacts / "update.log").open("wb") as log:
                subprocess.run([args.installer, "install", serial, "--adb", adb[0], "--package", args.station,
                                "--model", "keep"], check=True, stdout=log, stderr=subprocess.STDOUT)
            require(panel.request("/api/state")["settings"] == settings, "settings changed across update")
            require(guest("shell", "sha256sum", model_path) == selection, "wake selection changed across update")
            stage("restart and verify settings")
            old_pid = guest("shell", "cat /tmp/goodwin.pid")
            service = "/data/init.d/S96goodwin"
            if board == "yandexmini" and guest("shell", "test -x /etc/init.d/S95data-services && echo data || echo sysv") == "sysv":
                require(guest("shell", "readlink /etc/init.d/S96goodwin") == service, "missing Mini 1 boot service")
                service = "/etc/init.d/S96goodwin"
            guest("shell", f"{service} restart")
            require(guest("shell", "cat /tmp/goodwin.pid") != old_pid, "service PID did not change")
            wait_for(lambda: panel.request("/api/access")["authorized"], "panel did not restore its session")
            require(panel.request("/api/state")["settings"] == settings, "settings changed across restart")
            require(panel.request("/api/capabilities") == capabilities, "hardware profile changed across restart")
            stage("voice request and emulated playback")
            wait_for(lambda: panel.request("/api/state")["microphone"], "microphone did not connect")
            bridge = ("127.0.0.1", int(os.environ["GOODWIN_BRIDGE_PORT"]))
            with socket.create_connection(bridge, timeout=8) as sock, sock.makefile("rb") as stream:
                mic_level(sock, stream, 0)
                logo_pixels = 6 if board == "pickle" else 0
                lit_pixels = pixels + logo_pixels
                channels = lit_pixels * 3
                check_playback_lights = pixels == 3 or board == "pickle"
                lights, triggers = (sysfs_lights(guest, ring_prefix, pixels, "clock" in indicators)
                                    if ring_prefix else (None, None))
                if board == "pickle":
                    lights = pickle_lights(guest)
                idle = lights() if lights else None
                if logo_pixels:
                    require(idle[:channels] == [1, 2, 3] * pixels + [4, 5, 6] * logo_pixels,
                            "could not seed distinct ring and logo frames")
                native_triggers = triggers() if triggers else None
                request_id = panel.request("/api/test", "POST", {"mode": "manual"})["request_id"]
                mic_level(sock, stream, 6000)
                if lights:
                    def active():
                        frame = lights()
                        for i in range(0, channels, 3):
                            if not any(frame[i:i+3]) or frame[i:i+3] == idle[i:i+3]:
                                return None
                        if check_playback_lights and frame[:channels] != frame[:3] * lit_pixels:
                            return None
                        if len(frame) > channels and frame[channels:] == idle[channels:]:
                            return None
                        if board == "plum" and any(frame[-4:]):
                            return None
                        return frame
                    listening = wait_for(active, "indicators did not show the listening scene", timeout=3)

                def speaking():
                    frame = lights()[:channels]
                    pixel = frame[:3]
                    if (0 < sum(pixel) < sum(listening[:3]) and frame == pixel * lit_pixels
                            and frame != idle[:channels]):
                        return frame
                    return None
                time.sleep(0.8)
                mic_level(sock, stream, 0)
                report, speaking_ring = verify_output(stream, provider, panel, request_id,
                                                      speaking if check_playback_lights else None)
                if lights:
                    wait_for(lambda: lights() == idle, "indicators did not restore their idle frame", timeout=5)
                if triggers:
                    wait_for(lambda: triggers() == native_triggers, "ring triggers were not restored", timeout=5)
            require(provider.calls == ["/v1/audio/transcriptions", "/v1/chat/completions", "/v1/audio/speech"],
                    f"unexpected provider calls: {provider.calls}")
            if lights or board == "yandexmini":
                stage("mute and reconnect microphone")
                panel.request("/api/settings/microphone", "PUT", {"muted": True})
                wait_for(lambda: not panel.request("/api/state")["microphone"], "muting did not close capture")
                panel.request("/api/settings/microphone", "PUT", {"muted": False})
                wait_for(lambda: panel.request("/api/state")["microphone"], "unmuting did not reconnect capture")
            result = {"board": board, "device": capabilities["device"], "indicators": capabilities["indicators"],
                      "request_id": request_id, "input_burst_ms": provider.burst_ms,
                      "provider_calls": provider.calls, "reply_tones_hz": REPLY_TONES,
                      "transcript": report["transcript"], "answer": report["answer"]}
            if check_playback_lights:
                restored = lights()
                scenes = {"idle": idle, "listening": listening, "speaking": speaking_ring, "restored": restored}
                result["ring_bgr"] = {name: frame[:pixels * 3] for name, frame in scenes.items()}
                if logo_pixels:
                    result["logo_bgr"] = {name: frame[pixels * 3:channels] for name, frame in scenes.items()}
                if "clock" in indicators:
                    result["clock_segments"] = {"idle": idle[channels:], "listening": listening[channels:],
                                                "restored": restored[channels:]}
            (artifacts / "voice.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        finally:
            provider.shutdown()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--installer", required=True, type=Path)
    parser.add_argument("--station", required=True, type=Path)
    parser.add_argument("--plugin", required=True, type=Path)
    parser.add_argument("--model-dir", required=True, type=Path)
    args = parser.parse_args()
    artifacts = Path(os.environ["GOODWIN_KUYASE_ARTIFACTS"])
    try:
        run(args, artifacts)
    except Exception as error:
        (artifacts / "failure.txt").write_text(str(error) + "\n", encoding="utf-8")
        raise
