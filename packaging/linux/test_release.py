#!/usr/bin/env python3
"""Real signature verification on disposable releases; never installs a package."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, HERE / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


release = load("release", "install-release.py")
build = load("build", "build.py")


class ReleaseTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory()
        cls.home = Path(cls.temp.name) / "gpg"
        cls.home.mkdir(mode=0o700)
        cls.env = dict(os.environ, GNUPGHOME=str(cls.home))
        for identity in ("Release fixture <release@example.invalid>", "Other fixture <other@example.invalid>"):
            subprocess.run([
                "gpg", "--batch", "--pinentry-mode", "loopback", "--passphrase", "",
                "--quick-generate-key", identity, "ed25519", "sign", "1d",
            ], env=cls.env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        cls.keyring = Path(cls.temp.name) / "trusted.gpg"
        cls.keyring.write_bytes(subprocess.check_output(["gpg", "--export", "release@example.invalid"], env=cls.env))

    @classmethod
    def tearDownClass(cls):
        subprocess.run(["gpgconf", "--kill", "gpg-agent"], env=cls.env, check=True)
        cls.temp.cleanup()

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.incoming = self.root / "incoming"
        self.staging = self.root / "staging"
        self.incoming.mkdir()
        self.staging.mkdir()
        self.package = self.incoming / "sketos_0.9.0~preview.1-1_amd64.deb"
        self.package.write_bytes(b"disposable package content")
        self.manifest = {
            "format": 1, "package": self.package.name, "version": "0.9.0~preview.1-1",
            "architecture": "amd64", "storage_contract": "0" * 64,
            "size": self.package.stat().st_size,
            "sha256": hashlib.sha256(self.package.read_bytes()).hexdigest(),
        }

    def tearDown(self):
        self.temp.cleanup()

    def sign(self, identity="release@example.invalid"):
        path = self.incoming / "release.json"
        path.write_text(json.dumps(self.manifest))
        subprocess.run([
            "gpg", "--batch", "--yes", "--local-user", identity, "--armor", "--detach-sign", str(path)
        ], env=self.env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def verify(self):
        # Only dpkg metadata is substituted on macOS; gpgv and all file handling
        # are real. Full .deb identity and service tests run separately on Linux.
        def metadata(command, **kwargs):
            if command[:2] == ["dpkg", "--print-architecture"]:
                return "amd64\n"
            if command[0] == "dpkg-deb":
                return "sketos\n0.9.0~preview.1-1\namd64\n"
            raise AssertionError(command)
        with patch.object(release.subprocess, "check_output", side_effect=metadata):
            return release.verify(self.incoming, self.staging, self.keyring)

    def test_accepts_pinned_signature_and_exact_package(self):
        self.sign()
        manifest, package = self.verify()
        self.assertEqual(manifest, self.manifest)
        self.assertEqual(package.read_bytes(), self.package.read_bytes())

    def test_rejects_unknown_signer_before_reading_package(self):
        self.sign("other@example.invalid")
        self.package.unlink()
        with self.assertRaises(subprocess.CalledProcessError):
            self.verify()

    def test_rejects_changed_signed_manifest(self):
        self.sign()
        with (self.incoming / "release.json").open("a") as stream:
            stream.write(" ")
        with self.assertRaises(subprocess.CalledProcessError):
            self.verify()

    def test_rejects_changed_package(self):
        self.sign()
        self.package.write_bytes(b"X" * self.manifest["size"])
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            self.verify()

    def test_rejects_signed_path_traversal(self):
        self.manifest["package"] = "../outside.deb"
        self.sign()
        with self.assertRaisesRegex(ValueError, "package name"):
            self.verify()

    def test_refuses_linked_package(self):
        self.sign()
        target = self.root / "outside.deb"
        self.package.rename(target)
        self.package.symlink_to(target)
        with self.assertRaises(OSError):
            self.verify()

    def test_refuses_oversized_input(self):
        path = self.root / "oversized"
        path.write_bytes(b"12345")
        with self.assertRaises(ValueError):
            release.private_copy(path, self.root / "copy", 4)

    def test_storage_changes_require_a_new_contract(self):
        for name in ("src/core-format.txt", "src/core.rs", "src/schema.sql", "src/workspace.rs", "src/workspace/storage.rs"):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(name)
        original = build.storage_contract(self.root)
        (self.root / "src/workspace/storage.rs").write_text("changed storage")
        self.assertNotEqual(build.storage_contract(self.root), original)
        (self.root / "src/workspace/storage.rs").write_text("src/workspace/storage.rs")
        self.assertEqual(build.storage_contract(self.root), original)

    def test_package_retains_config_and_omits_source_updater(self):
        binaries = self.root / "binaries"
        binaries.mkdir()
        for name in build.BINS:
            (binaries / name).write_text("fixture")
        stage = self.root / "package"
        build.stage_package(stage, binaries, "0.9.0~preview.1-1", "amd64", "libc6", "a" * 64)
        self.assertEqual((stage / "DEBIAN/conffiles").read_text(), "/etc/hearth/service.conf\n")
        self.assertFalse((stage / "usr/lib/hearth/hearth-update").exists())
        self.assertIn("a" * 64, (stage / "DEBIAN/preinst").read_text())
        self.assertFalse((stage / "var/lib/hearth").exists())


if __name__ == "__main__":
    unittest.main()
