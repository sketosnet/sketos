"""Gateway boundary tests; uses only disposable unprivileged loopback listeners."""
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
from pathlib import Path
import threading
import unittest
from unittest.mock import patch
import tempfile
import sys
import os
import json

spec = importlib.util.spec_from_file_location("dev_lan", Path(__file__).with_name("dev-lan.py"))
lan = importlib.util.module_from_spec(spec)
spec.loader.exec_module(lan)


class Upstream(BaseHTTPRequestHandler):
    def do_POST(self):
        self.server.seen = (self.path, dict(self.headers), self.rfile.read(int(self.headers["Content-Length"])))
        self.send_response(201)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"ok":true}')

    def log_message(self, *args):
        pass


class GatewayTests(unittest.TestCase):
    def setUp(self):
        self.upstream = ThreadingHTTPServer(("127.0.0.1", 0), Upstream)
        self.upstream.seen = None
        self.settings = {"enabled": True, "hostname": "sketos.local"}
        self.gateway = ThreadingHTTPServer(("127.0.0.1", 0), lan.handler("sketos.local", self.upstream.server_port, "private-token", lambda: dict(self.settings)))
        for server in (self.upstream, self.gateway):
            threading.Thread(target=server.serve_forever, daemon=True).start()

    def tearDown(self):
        for server in (self.upstream, self.gateway):
            server.shutdown()
            server.server_close()

    def send(self, headers, body=b'{}'):
        conn = http.client.HTTPConnection("127.0.0.1", self.gateway.server_port, timeout=3)
        conn.putrequest("POST", "/api/status", skip_host=True)
        for key, value in headers:
            conn.putheader(key, value)
        conn.endheaders(body)
        response = conn.getresponse()
        data = response.read()
        conn.close()
        return response.status, data

    def test_same_origin_preserves_auth_and_replaces_forwarded_identity(self):
        status, body = self.send([("Host", "sketos.local"), ("Origin", "http://sketos.local"),
            ("Content-Length", "2"), ("Authorization", "Bearer account-key"),
            ("X-Hearth-Peer", "1.2.3.4"), ("X-Hearth-Proxy", "forged"), ("X-Forwarded-For", "1.2.3.4")])
        self.assertEqual((status, body), (201, b'{"ok":true}'))
        path, headers, data = self.upstream.seen
        self.assertEqual(path, "/api/status")
        self.assertEqual(headers["Authorization"], "Bearer account-key")
        self.assertEqual(headers["Host"], "127.0.0.1:" + str(self.upstream.server_port))
        self.assertEqual(headers["Origin"], "http://" + headers["Host"])
        self.assertEqual(headers["X-Hearth-Peer"], "127.0.0.1")
        self.assertEqual(headers["X-Hearth-Proxy"], "private-token")
        self.assertNotIn("X-Forwarded-For", headers)
        self.assertEqual(data, b'{}')

    def test_rejects_cross_origin_ambiguous_and_oversized_requests(self):
        for headers in [
            [("Host", "evil.example")],
            [("Host", "sketos.local"), ("Origin", "http://evil.example")],
            [("Host", "sketos.local"), ("Host", "evil.example")],
            [("Host", "sketos.local"), ("Content-Length", "2"), ("Content-Length", "2")],
            [("Host", "sketos.local"), ("Transfer-Encoding", "chunked")],
            [("Host", "sketos.local"), ("Content-Length", str(lan.MAX_BODY + 1))],
        ]:
            with self.subTest(headers=headers):
                self.assertIn(self.send(headers)[0], (403, 413))
                self.assertIsNone(self.upstream.seen)

    def test_configuration_changes_take_effect_without_restarting_listener(self):
        headers = [("Host", "sketos.local"), ("Content-Length", "2")]
        self.settings["enabled"] = False
        self.assertEqual(self.send(headers)[0], 403)
        self.assertIsNone(self.upstream.seen)
        self.settings.update(enabled=True, hostname="renamed.local")
        self.assertEqual(self.send(headers)[0], 403)
        self.assertIsNone(self.upstream.seen)
        self.assertEqual(self.send([("Host", "renamed.local"), ("Content-Length", "2")])[0], 201)

    def test_saved_configuration_survives_restart_and_invalid_values_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            runtime = Path(directory)
            self.assertFalse(lan.read_configuration(runtime, 8788)["enabled"])
            config = lan.write_configuration(runtime, "sketos.local", 8788, True)
            self.assertEqual(lan.read_configuration(runtime, 8788), config)
            self.assertFalse(lan.read_configuration(runtime, 8787)["enabled"])
            lan.write_configuration(runtime, "renamed.local", 8788, False)
            self.assertFalse(lan.read_configuration(runtime, 8788)["enabled"])
            (runtime / "lan-config.json").write_text('{"enabled": true}')
            self.assertFalse(lan.read_configuration(runtime, 8788)["enabled"])
            (runtime / "lan-config.json").write_text('[]')
            self.assertFalse(lan.read_configuration(runtime, 8788)["enabled"])

    def test_approved_service_uses_configuration_without_native_authorization(self):
        with tempfile.TemporaryDirectory() as directory:
            args = ["dev-lan.py", "--repo", directory, "--hostname", "renamed", "--port", str(self.upstream.server_port)]
            with patch.object(lan.os, "geteuid", return_value=501), patch.object(sys, "argv", args), patch.object(sys, "platform", "darwin"), patch.object(lan, "approved_job", return_value=True), patch.object(lan.subprocess, "run", side_effect=AssertionError("Must not invoke native authorization or launchctl")):
                lan.main()
            runtime = Path(directory) / "target/dev"
            self.assertEqual(lan.read_configuration(runtime, self.upstream.server_port)["hostname"], "renamed.local")
            with patch.object(lan.os, "geteuid", return_value=501), patch.object(sys, "argv", args + ["--disable"]), patch.object(sys, "platform", "darwin"), patch.object(lan, "approved_job", return_value=True), patch.object(lan.subprocess, "run", side_effect=AssertionError("Must not uninstall the approved job")):
                lan.main()
            self.assertFalse(lan.read_configuration(runtime, self.upstream.server_port)["enabled"])

    def test_checkout_edits_do_not_invalidate_approved_installed_gateway(self):
        from types import SimpleNamespace
        with tempfile.TemporaryDirectory() as directory:
            base=Path(directory);install=base/"install";install.mkdir();cap=install/"gateway.json";gateway=install/"gateway.py";plist=base/"gateway.plist"
            gateway.write_text("approved installed code");plist.write_text("fixture")
            config={"protocol":lan.PROTOCOL,"uid":os.getuid(),"repo":str(base.resolve()),"port":8788,"code":lan.hashlib.sha256(gateway.read_bytes()).hexdigest()};cap.write_text(json.dumps(config))
            real_lstat=Path.lstat
            def root_owned(path):
                info=real_lstat(path)
                return SimpleNamespace(st_uid=0,st_mode=info.st_mode & ~0o022)
            with patch.object(lan,"INSTALL",install),patch.object(lan,"CAPABILITY",cap),patch.object(lan,"PLIST",plist),patch.object(Path,"lstat",root_owned),patch.object(lan.subprocess,"run",return_value=SimpleNamespace(returncode=0)):
                args=SimpleNamespace(repo=base,port=8788)
                self.assertTrue(lan.approved_job(args))
                config["protocol"]+=1;cap.write_text(json.dumps(config));self.assertFalse(lan.approved_job(args))

    def test_hostname_validation(self):
        self.assertEqual(lan.hostname("Sketos.local"), "sketos.local")
        for name in ("x.example.com", "../foo", "--foo", "", "x;command"):
            with self.assertRaises(ValueError):
                lan.hostname(name)


if __name__ == "__main__":
    unittest.main()
