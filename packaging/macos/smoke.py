"""Check a universal package without installing or contacting another machine."""
import http.client
import json
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile


def check(*command):
    subprocess.run(command, check=True, timeout=90)


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    check("pkgutil", "--expand-full", sys.argv[1], root / "expanded")
    payload = root / "expanded/Payload"
    app = payload / "Applications/Sketos.app"
    server = payload / "Library/Application Support/Hearth/bin/hearth-server"
    for path in (app, server):
        check("codesign", "--verify", "--deep", "--strict", "--all-architectures", path)
    for path in (app / "Contents/MacOS/Sketos", server):
        assert set(subprocess.check_output(["lipo", "-archs", str(path)], text=True).split()) == {"arm64", "x86_64"}
        assert str(Path.home()).encode() + b"/" not in path.read_bytes(), "Local home path in package"
        print(path.name, "verified", flush=True)
    core = root / "fixture"
    login = {"user": "owner", "password": secrets.token_hex(20)}
    for first in (True, False):
        args = [server, "--data", core, "--port", "0"]
        if first:
            args.append("--init")
        child = subprocess.Popen(args, stdout=subprocess.PIPE, text=True)
        try:
            child.stdout.readline()
            address = child.stdout.readline().strip()
            assert address.startswith("http://127.0.0.1:")
            host = address.split("/")[2]

            def api(action, params, bearer=""):
                connection = http.client.HTTPConnection(host, timeout=15)
                connection.request("POST", "/api/" + action, json.dumps(params), {
                    "Content-Type": "application/json", "Authorization": "Bearer " + bearer})
                response = connection.getresponse()
                assert response.status == 200, (action, response.status)
                return json.load(response)

            if first:
                code = (core / "setup-link").read_text().strip().split("#")[1]
                session = api("claim", dict(login, name="Fixture"), code)
            else:
                session = api("login", login)
            status = api("status", {}, session["token"])
            assert status["name"] == "Fixture" and not status["remote"].get("running")
        finally:
            child.terminate()
            child.wait(timeout=15)
    print("Verified local household creation, restart and login")
