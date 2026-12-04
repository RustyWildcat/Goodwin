"""Browser acceptance test. Build goodwin and goodwin-server first (see server/README.md)."""
import argparse
import base64
import hashlib
import ipaddress
import json
import os
import secrets
import socket
import sqlite3
import subprocess
import tempfile
import time
from contextlib import ExitStack, closing
from datetime import datetime, timedelta, timezone
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID


def certificate(directory):
    key = ec.generate_private_key(ec.SECP256R1())
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Goodwin test")])
    now = datetime.now(timezone.utc)
    cert = (x509.CertificateBuilder().subject_name(name).issuer_name(name)
            .public_key(key.public_key()).serial_number(x509.random_serial_number())
            .not_valid_before(now - timedelta(minutes=5)).not_valid_after(now + timedelta(days=1))
            .add_extension(x509.SubjectAlternativeName([x509.IPAddress(ipaddress.ip_address("127.0.0.1"))]), False)
            .sign(key, hashes.SHA256()))
    pem = cert.public_bytes(serialization.Encoding.PEM)
    (directory / "cert.pem").write_bytes(pem)
    (directory / "key.pem").write_bytes(key.private_bytes(serialization.Encoding.PEM,
        serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
    public = key.public_key().public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
    return pem.decode(), base64.b64encode(hashlib.sha256(public).digest()).decode()


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def stop(process):
    if process.poll() is None:
        process.terminate()
        process.wait(timeout=10)


def start(stack, binary, args, port, env=None):
    log = stack.enter_context(tempfile.TemporaryFile())
    process = subprocess.Popen([binary, *args], stdout=log, stderr=log, env=env)
    stack.callback(stop, process)
    for _ in range(150):
        if process.poll() is not None:
            log.seek(0)
            raise RuntimeError(log.read().decode(errors="replace"))
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=.2):
                return process
        except OSError:
            time.sleep(.1)
    raise RuntimeError("Service did not listen")


def setup_password(page, password):
    page.get_by_label("Password", exact=True).fill(password)
    page.get_by_label("Confirm password", exact=True).fill(password)
    page.get_by_role("button", name="Create password").click()


def check(bin_dir, chrome):
    from playwright.sync_api import expect, sync_playwright

    suffix = ".exe" if os.name == "nt" else ""
    server = bin_dir / ("goodwin-server" + suffix)
    speaker = bin_dir / ("goodwin" + suffix)
    with tempfile.TemporaryDirectory() as temp, ExitStack() as stack:
        root = Path(temp)
        host_dir, station_dir = root / "server", root / "station"
        subprocess.run([server, "init", host_dir], check=True)
        subprocess.run([speaker, "setup", station_dir], check=True)
        # A disabled package exercises inventory without needing hardware or an external provider.
        installed = station_dir / "plugins/installed/timers"
        (installed / "package/bin").mkdir(parents=True)
        (installed / "package/bin/fixture.wasm").write_bytes(bytes.fromhex("0061736d01000000"))
        (installed / "disabled").mkdir()
        (installed / "package/manifest.json").write_text(json.dumps({
            "id": "timers", "version": "1.0", "title": {"en": "Fixture", "ru": "Тест"}, "apiVersion": 1,
            "target": "wasm32", "executable": "bin/fixture.wasm"
        }))
        (installed / "data").mkdir()
        legacy = installed / "data/timers.json"
        legacy_state = json.dumps({"next_id": 1, "timers": [{"id": 1, "name": "Local tea", "seconds": 300,
            "expiresAt": int(time.time() * 1000) + 300000, "completed": False}]}).encode()
        legacy.write_bytes(legacy_state)
        expected_ca, spki = certificate(root)
        server_port = free_port()
        address = f"127.0.0.1:{server_port}"
        server_args = ["serve", host_dir, address, root / "cert.pem", root / "key.pem"]
        host = start(stack, server, server_args, server_port)
        station_port = free_port()
        station_address = f"127.0.0.1:{station_port}"
        speaker_args = ["serve", station_dir, station_address]
        station = start(stack, speaker, speaker_args, station_port)
        pw = stack.enter_context(sync_playwright())
        browser = pw.chromium.launch(channel=chrome, args=[f"--ignore-certificate-errors-spki-list={spki}"])
        stack.callback(browser.close)
        context = browser.new_context(locale="en-US")
        errors = []
        owner, local = context.new_page(), context.new_page()
        for page in [owner, local]:
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.set_default_timeout(12000)
        server_url = "https://" + address
        station_url = "http://" + station_address
        owner.goto(server_url)
        password = secrets.token_urlsafe(16)
        setup_password(owner, password)
        expect(owner.get_by_role("heading", name="Homes")).to_be_visible()
        owner.get_by_role("button", name="Panel options").click()
        owner.get_by_role("button", name="Sign out").click()
        owner.get_by_label("Password", exact=True).fill(password)
        owner.get_by_role("button", name="Sign in").click()
        owner.get_by_label("New home name").fill("Home")
        owner.get_by_role("button", name="Create home").click()
        owner.get_by_label("New room name").fill("Kitchen")
        owner.get_by_role("button", name="Create room").click()

        kitchen = owner.get_by_label("Room", exact=True)
        expect(kitchen.locator("option:checked")).to_have_text("Kitchen")
        owner.get_by_label("New room name").fill("Hall")
        owner.get_by_role("button", name="Create room").click()
        expect(kitchen.locator("option:checked")).to_have_text("Hall")
        owner.get_by_label("New home name").fill("Work")
        owner.get_by_role("button", name="Create home").click()
        home_choice = owner.get_by_label("Home", exact=True)
        expect(home_choice.locator("option:checked")).to_have_text("Work")
        owner.get_by_label("New room name").fill("Kitchen")
        owner.get_by_role("button", name="Create room").click()
        expect(kitchen.locator("option:checked")).to_have_text("Kitchen")
        home_choice.select_option(label="Home")
        kitchen.select_option(label="Kitchen")

        def invite(name):
            owner.get_by_label("Speaker name").fill(name)
            with owner.expect_response(lambda r: r.url.endswith("/invitations") and r.request.method == "POST") as response:
                owner.get_by_role("button", name="Create invitation").click()
            assert response.value.ok
            text = json.dumps(response.value.json()["invitation"], separators=(",", ":"))
            expect(owner.get_by_label("One-time invitation")).to_have_value(text)
            expect(owner.locator("time")).to_be_visible()
            return owner.get_by_label("One-time invitation").input_value()

        first = invite("Kitchen Mini")
        owner.get_by_text("Server certificate", exact=True).click()
        ca = owner.get_by_label("Trusted certificate (PEM)").input_value()
        assert ca.strip() == expected_ca.strip()
        local.goto(station_url)
        setup_password(local, secrets.token_urlsafe(16))
        local.get_by_role("link", name="Station", exact=True).click()
        local.get_by_role("link", name="Home server").click()
        pair_path = "/settings/home-server"
        expect(local).to_have_url(station_url + pair_path)

        def pair(invitation, certificate_pem):
            local.get_by_label("One-time invitation").fill(invitation)
            local.get_by_label("Trusted certificate").fill(certificate_pem)
            local.get_by_role("button", name="Trust and connect").click()

        pair(first, ca)
        device = owner.locator("article").filter(has_text="Kitchen Mini")
        expect(device.get_by_text("Online", exact=True)).to_be_visible()
        expect(device.get_by_text("timers · 1.0 · Disabled")).to_be_visible()
        expect(local.get_by_role("status").filter(has_text="Online")).to_be_visible()
        assert host.poll() is None and station.poll() is None
        print("PASS both panels: owner login, room, invitation, TLS, online speaker and plugin inventory", flush=True)

        owner.get_by_label("Name (optional)").fill("Tea")
        owner.get_by_label("Sound destination").select_option(label="Kitchen")
        with owner.expect_response(lambda r: r.url.endswith("/timers") and r.request.method == "POST") as created:
            owner.get_by_role("button", name="Start timer").click()
        assert created.value.status == 201
        replay = owner.evaluate("""async ([url, body]) => {
            const r = await fetch(url, {method: 'POST', headers: {'Content-Type':'application/json'}, body});
            return [r.status, await r.json()];
        }""", [created.value.url, created.value.request.post_data])
        assert replay == [200, created.value.json()]
        assert legacy.read_bytes() == legacy_state
        expect(owner.get_by_text("Local tea", exact=True)).to_have_count(0)
        expect(owner.get_by_text("Tea", exact=True)).to_be_visible()
        owner.once("dialog", lambda dialog: dialog.accept())
        owner.get_by_role("button", name="Cancel timer “Tea”?").click()
        expect(owner.get_by_text("Tea", exact=True)).to_have_count(0)
        print("PASS home timer form: create, repeat, list and cancel", flush=True)

        home_choice.select_option(label="Work")
        expect(owner.get_by_text("No speakers in this room yet.")).to_be_visible()
        home_choice.select_option(label="Home")
        kitchen.select_option(label="Kitchen")
        expect(device.get_by_text("Online", exact=True)).to_be_visible()

        def device_session():
            with closing(sqlite3.connect(host_dir / "homes.sqlite3")) as db:
                return db.execute("SELECT session FROM devices WHERE name='Kitchen Mini'").fetchone()[0]

        original_session = device_session()
        assert original_session
        binding = station_dir / "home-server.json"
        original = binding.read_bytes()
        pair(first, ca)
        expect(local.get_by_role("alert").filter(has_text="already used")).to_be_visible()
        second = invite("Second speaker")
        pair(second.replace("127.0.0.1", "localhost"), ca)
        expect(local.get_by_role("alert").filter(has_text="certificate")).to_be_visible()
        pair(second, "")
        expect(local.get_by_role("alert").filter(has_text="certificate")).to_be_visible()
        with closing(sqlite3.connect(host_dir / "homes.sqlite3")) as db:
            with db:
                db.execute("UPDATE invites SET expires=0")
                db.execute("INSERT INTO homes VALUES ('other','Other home')")
                db.execute("INSERT INTO rooms VALUES ('other','other-room','Kitchen')")
        pair(second, ca)
        expect(local.get_by_role("alert").filter(has_text="expired")).to_be_visible()
        assert binding.read_bytes() == original
        assert device_session() == original_session
        expect(device.get_by_text("Online", exact=True)).to_be_visible()
        for path in ["invitations", "devices/unused/revoke"]:
            result = owner.evaluate("""async path => (await fetch('/api/homes/other/' + path,
              {method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({name:'Other',room:'other-room'})})).status""", path)
            assert result == 403
        assert host.poll() is None and station.poll() is None
        print("PASS replay, expiry, TLS trust and hostname rejection, binding preservation and home authorization", flush=True)

        stop(station)
        station = start(stack, speaker, speaker_args, station_port)
        local.goto(station_url + pair_path)
        expect(local.get_by_role("status").filter(has_text="Online")).to_be_visible(timeout=25000)
        expect(device.get_by_text("Online", exact=True)).to_be_visible()
        stop(host)
        expect(local.get_by_role("status").filter(has_text="Offline")).to_be_visible(timeout=25000)
        local.reload()
        expect(local.get_by_role("heading", name="Home server")).to_be_visible()
        host = start(stack, server, server_args, server_port)
        owner.reload()
        kitchen.select_option(label="Kitchen")
        expect(device.get_by_text("Online", exact=True)).to_be_visible(timeout=25000)
        device.get_by_role("button", name="Revoke access").click()
        owner.get_by_role("dialog").get_by_role("button", name="Revoke access").click()
        expect(device.get_by_text("Access revoked")).to_be_visible()
        expect(local.get_by_role("status").filter(has_text="Access revoked")).to_be_visible(timeout=30000)
        assert host.poll() is None and station.poll() is None
        assert not errors, errors
        print("PASS restart, offline local panel, reconnection and live revocation", flush=True)
        assert legacy.read_bytes() == legacy_state


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin-dir", type=Path, default=Path("target/debug"))
    parser.add_argument("--channel", default="chrome")
    args = parser.parse_args()
    check(args.bin_dir.resolve(), args.channel)
