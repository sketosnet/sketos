"""Run the signed bundle as an isolated temporary household on a disposable Mac."""
import json
import os
import plistlib
from pathlib import Path
import secrets
import re
import subprocess
import sys
import tempfile
import time
import urllib.request

client = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def request(action, token, **params):
    req = urllib.request.Request(
        "http://127.0.0.1:8787/api/" + action, json.dumps(params).encode(),
        {"Authorization": "Bearer " + token, "Content-Type": "application/json"},
    )
    with client.open(req, timeout=8) as res:
        return json.load(res)


base = Path("/Library/Application Support/Hearth")
job = "system/net.sketos.server"
store = base / "Data/core"
enrollment = base / "Console/enroll"
login = {"user": "alex", "password": secrets.token_hex(24)}
uid = int((base / "service-id").read_text())
assert 400 <= uid < 500
assert not (Path.home() / ".local/share/hearth-test").exists()


def sudo(*cmd):
    return subprocess.check_output(["sudo", *cmd], text=True, timeout=90)


def wait_ready(previous=None):
    for _ in range(55):
        info = sudo("launchctl", "print", job)
        m = re.search(r"^\s*pid = (\d+)", info, re.M)
        if m and m[1] != previous:
            try:
                with client.open("http://127.0.0.1:8787/", timeout=3) as res:
                    assert b"<title>Sketos Core</title>" in res.read()
                assert int(sudo("ps", "-o", "uid=", "-p", m[1])) == uid
                return m[1]
            except (OSError, subprocess.CalledProcessError):
                pass
        time.sleep(1)
    raise RuntimeError("Expected a running system service")


def menu(expected):
    with tempfile.TemporaryDirectory(dir=Path.home(), prefix="hearth-ci-") as outside:
        fixture = Path(outside) / "Sketos-guard.fixture"
        contents = os.urandom(256)
        fixture.write_bytes(contents)
        with fixture.open("r+b"):
            pass
        subprocess.run([sys.argv[1], "--check-install", fixture, expected], check=True, timeout=30)
        assert list(Path(outside).iterdir()) == [fixture] and fixture.read_bytes() == contents


plist = Path("/Library/LaunchDaemons/net.sketos.server.plist")
definition = plistlib.loads(plist.read_bytes())
assert plist.stat().st_uid == 0 and not (plist.stat().st_mode & 0o022)
assert definition["RunAtLoad"] and definition["KeepAlive"]
assert definition["UserName"] == definition["GroupName"] == "_hearth"
assert definition["EnvironmentVariables"]["HOME"] == "/var/empty"
assert definition["ProgramArguments"] == [
    "/usr/bin/sandbox-exec", "-f", str(base / "bin/Core.sb"), str(base / "bin/hearth-server"),
    "--mac-service", "--data", str(store),
]
pid = wait_ready()
assert sudo("stat", "-f", "%u:%g:%Lp", store).strip() == f"{uid}:{uid}:700"
assert sudo("stat", "-f", "%u:%g:%Lp", enrollment).strip() == f"{uid}:80:640"
assert not os.access(store, os.R_OK)
groups = {int(n) for n in sudo("id", "-G", "_hearth").split()}
assert uid in groups and groups.isdisjoint({0, 80}), groups
menu("setup")
assert wait_ready() == pid
token = request("claim", enrollment.read_text(), name="VM", **login)["token"]
assert not enrollment.exists()
menu("login")
assert wait_ready() == pid
status = request("status", token)
assert Path(status["volume"]["path"]) == store
assert status["release"]["channel"] == "Mac app"
request("check-storage", token)
request("set-app", token, app="notes", enabled=True)
scope = request("launch", token, app="notes")["token"]
request("save-item", scope, change={"op": "sandbox-check-item", "data": {"title": "Sandbox", "body": "One"}})
bundle = request("bundle", token)
assert request("verify-bundle", token, **bundle)["count"] == 1
inventory = request("storage", token)
assert inventory["localOnly"] and len(inventory["mounts"]) == 1 and not inventory["devices"]
assert inventory["mounts"][0]["path"] == str(store)
print("Verified service user, private permissions, enrollment, UI exit, local storage, Notes and backup")


def previous_household():
    assert not enrollment.exists()
    session = request("login", "", **login)["token"]
    status = request("status", session)
    assert status["name"] == "VM" and "notes" in status["apps"]
    assert request("verify-bundle", session, **bundle)["count"] == 1


sudo("launchctl", "kill", "SIGKILL", job)
pid = wait_ready(pid)
previous_household()
print("Verified launchd restart after forced service exit")
sudo("/usr/sbin/installer", "-pkg", str(Path(sys.argv[2]).resolve()), "-target", "/")
pid = wait_ready(pid)
previous_household()
assert not (Path.home() / ".local/share/hearth-test").exists()
print("Verified same-store package reinstall and fresh login")

# Stop the job before checking the startup guard, so a port conflict cannot
# make an unrestricted service look like it was rejected by the policy.
sudo("launchctl", "bootout", job)
for _ in range(35):
    if subprocess.run(["sudo", "kill", "-0", pid], capture_output=True).returncode != 0:
        break
    time.sleep(1)
else:
    raise RuntimeError("launchd did not stop Core")
unprotected = subprocess.run(["sudo", "-u", "_hearth", *definition["ProgramArguments"][3:]],
                             capture_output=True, timeout=15)
assert unprotected.returncode != 0 and b"service write restriction inactive" in unprotected.stderr
sudo("launchctl", "bootstrap", "system", plist)
wait_ready(pid)
previous_household()
print("Verified refusal without write policy and independent system job startup")

uninstall = base / "bin/uninstall"
assert uninstall.stat().st_uid == 0 and not uninstall.stat().st_mode & 0o022
declined = subprocess.run(["sudo", uninstall], capture_output=True, timeout=10)
assert declined.returncode != 0
pid = wait_ready()
previous_household()
sudo(uninstall, "--keep-data")
assert not plist.exists() and not (base / "bin/hearth-server").exists()
assert not Path("/Applications/Sketos.app").exists()
assert subprocess.run(["sudo", "launchctl", "print", job], capture_output=True).returncode != 0
assert sudo("stat", "-f", "%u:%g:%Lp", store).strip() == f"{uid}:{uid}:700"
sudo("/usr/sbin/installer", "-pkg", str(Path(sys.argv[2]).resolve()), "-target", "/")
wait_ready(pid)
previous_household()
print("Verified explicit removal, retained household and reinstallation")
