"""Fault tests on private fixtures only. Do not use a real household."""
import errno
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request

binary = Path(sys.argv[1]).resolve()
client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
credentials = {"user": "alex", "password": secrets.token_hex(24)}


def start(store, fresh=False):
    return subprocess.Popen(
        [binary, "--data", store, "--port", "0"] + (["--init"] if fresh else []),
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )


def console(server):
    notice = server.stdout.readline()
    url = server.stdout.readline().decode().strip()
    assert url.startswith("http://127.0.0.1:")
    assert "#" not in url and b"#" not in notice
    path = Path(server.args[2]) / "setup-link"
    if not path.exists():
        return url, ""
    assert path.stat().st_mode & 0o777 == 0o600
    link, sep, code = path.read_text().strip().partition("#")
    assert link == url and sep and len(code) == 43 and code.encode() not in notice
    return url, code


def request(url, action, key, **data):
    req = urllib.request.Request(url + "api/" + action, json.dumps(data).encode(),
                                 {"Authorization": "Bearer " + key, "Content-Type": "application/json"})
    with client.open(req, timeout=10) as res:
        return json.load(res)


def expect_storage_error(url, action, token, **params):
    try:
        request(url, action, token, **params)
    except urllib.error.HTTPError as response:
        assert response.code == 500, response.code
        response.close()
    else:
        raise AssertionError(f"Unexpected success for {action}")


with tempfile.TemporaryDirectory() as folder:
    fixture = Path(folder)
    data = fixture / "core"
    outside = fixture / "outside"
    outside.mkdir()
    marker = outside / "untouched"
    contents = os.urandom(256)
    marker.write_bytes(contents)
    with start(data, fresh=True) as server:
        try:
            url, key = console(server)
            token = request(url, "claim", key, name="Test", **credentials)["token"]
            assert data.stat().st_mode & 0o077 == 0
            request(url, "check-storage", token)
            request(url, "set-app", token, app="notes", enabled=True)
            scope = request(url, "launch", token, app="notes")["token"]
            request(url, "save-item", scope, change={"op":"safety-check-item", "data":{"title":"Trial","body":"Original"}})
            bundle = request(url, "bundle", token)
            assert request(url, "verify-bundle", token, **bundle)["count"] == 1
            with start(data) as duplicate:
                assert duplicate.wait(timeout=10) != 0 and not duplicate.stdout.read()
        finally:
            server.kill()
    before = (data / "Meta/hearth.sqlite").read_bytes()
    with start(data) as server:
        try:
            url, key = console(server)
            assert not key
            token = request(url, "login", "", **credentials)["token"]
            assert request(url, "status", token)["name"] == "Test"
            assert request(url, "verify-bundle", token, **bundle)["count"] == 1
            assert (data / "Meta/hearth.sqlite").read_bytes() == before
        finally:
            server.kill()
    for name, action in [("Meta", "set-app"), ("Data", "set-app"), ("backups", "backup"), ("recovery-keys", "backup")]:
        path = data / name
        path.rename(fixture / "preserved")
        path.symlink_to(outside, target_is_directory=True)
        with start(data) as server:
            try:
                url, _ = console(server)
                token = request(url, "login", "", **credentials)["token"]
                params = {"app": "notes", "enabled": False} if name in {"Meta", "Data"} else {}
                expect_storage_error(url, action, token, **params)
            finally:
                server.kill()
        path.unlink()
        (fixture / "preserved").rename(path)
        assert list(outside.iterdir()) == [marker] and marker.read_bytes() == contents
    data.rename(fixture / "detached")
    data.symlink_to(outside, target_is_directory=True)
    for fresh in (True, False):
        with start(data, fresh) as server:
            assert server.wait(timeout=10) != 0 and not server.stdout.read()
    assert list(outside.iterdir()) == [marker] and marker.read_bytes() == contents
    for verb in ["zfs", "media", "smb-config"]:
        p = subprocess.run([binary, "--data", data, verb, "--help"], capture_output=True, timeout=10)
        assert p.returncode != 0
print("PASS. Acknowledged workspace and archive survived a crash. Redirected writes and host commands refused.")


def test_full_volume(mount):
    # No supplied paths or physical devices. Only fill a mounted, bounded image.
    mib = 1024 * 1024
    if (not mount.is_mount() or mount.stat().st_dev == mount.parent.stat().st_dev
            or not 0 < os.statvfs(mount).f_blocks * os.statvfs(mount).f_frsize <= 48 * mib):
        raise RuntimeError("Expected an isolated filesystem of at most 48 MiB")
    data = mount / "test-core"
    workspace = data / "Meta/hearth.sqlite"
    filler = mount / "bounded.fixture"
    with start(data, fresh=True) as server:
        try:
            url, key = console(server)
            admin = request(url, "claim", key, name="Test", **credentials)["token"]
            request(url, "set-app", admin, app="notes", enabled=True)
            note = request(url, "launch", admin, app="notes")["token"]
            request(url, "save-item", note, change={
                "op": "initial-volume-save", "data": {"title": "Saved", "body": "First"}})
            before = workspace.read_bytes()
            data_bytes_before = sum(p.stat().st_size for p in (data / "Data").rglob("*") if p.is_file())
            block = os.urandom(64 * 1024)
            with filler.open("xb", buffering=0) as f:
                for _ in range(769):
                    try:
                        f.write(block)
                    except OSError as error:
                        if error.errno != errno.ENOSPC:
                            raise
                        break
                else:
                    raise AssertionError("Expected ENOSPC on the small test image")
            change = {"op": "retry-volume-save", "data": {"title": "Next", "body": "h" * (mib // 2)}}
            expect_storage_error(url, "save-item", note, change=change)
            assert workspace.read_bytes() == before
            filler.unlink()
            request(url, "save-item", note, change=change)
            after = workspace.read_bytes()
            assert sum(p.stat().st_size for p in (data / "Data").rglob("*") if p.is_file()) >= data_bytes_before + mib // 2
        finally:
            server.kill()
    with start(data) as server:
        try:
            url, _ = console(server)
            admin = request(url, "login", "", **credentials)["token"]
            assert request(url, "status", admin)["apps"] == ["notes"]
            assert workspace.read_bytes() == after
        finally:
            server.kill()
    print("PASS. A full disk rejected a save, preserved the previous version and allowed retry and restart.")


if (sys.platform == "darwin" and os.getenv("GITHUB_ACTIONS") == "true"
        and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted"):
    with tempfile.TemporaryDirectory() as folder:
        image = Path(folder) / "small.dmg"
        mount = Path(folder) / "test-volume"
        mount.mkdir()
        subprocess.run(["hdiutil", "create", "-size", "48m", "-fs", "HFS+",
                        "-volname", "SketosTest", image], check=True, timeout=45)
        subprocess.run(["hdiutil", "attach", "-nobrowse", "-mountpoint", mount, image],
                       check=True, timeout=45)
        try:
            test_full_volume(mount)
        finally:
            subprocess.run(["hdiutil", "detach", mount], check=True, timeout=45)
