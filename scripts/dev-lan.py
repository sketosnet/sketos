#!/usr/bin/env python3
"""macOS development-only HTTP gateway. No router, DNS-provider or TLS changes."""
import argparse
import ctypes
import http.client
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import ipaddress
import json
import os
from pathlib import Path
import plistlib
import pwd
import re
import secrets
import shlex
import socket
import stat
import subprocess
import sys
import threading
import tempfile
import time

LABEL = "net.sketos.server.dev-lan"
INSTALL = Path("/Library/Application Support/Hearth Development")
PLIST = Path("/Library/LaunchDaemons") / (LABEL + ".plist")
PROTOCOL = 2  # Bump for gateway security/behavior upgrades that require reinstallation.
CAPABILITY = INSTALL / "gateway.json"
MAX_BODY = 7 * 1024 * 1024
HOP = {"connection", "keep-alive", "proxy-authenticate", "proxy-authorization",
       "te", "trailer", "transfer-encoding", "upgrade", "expect"}


def hostname(value):
    value = value.lower().removesuffix(".local").rstrip(".")
    if not re.fullmatch(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?", value):
        raise ValueError("Choose a single hostname, for example sketos")
    return value + ".local"


def lan_address():
    route = subprocess.check_output(["/sbin/route", "-n", "get", "default"], text=True)
    interface = re.search(r"interface:\s*(\S+)", route).group(1)
    address = subprocess.check_output(["/usr/sbin/ipconfig", "getifaddr", interface], text=True).strip()
    if not ipaddress.ip_address(address).is_private:
        raise ValueError("Development LAN access requires a private network address")
    return address


def atomic_root_file(path, content, mode=0o644):
    # All parents are administrator-owned. Replace final links rather than following them.
    temp = path.with_name(path.name + ".new")
    fd = os.open(temp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, mode)
    try:
        with os.fdopen(fd, "wb") as out:
            out.write(content)
            out.flush()
            os.fsync(out.fileno())
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)


def write_configuration(runtime, name, backend, enabled):
    runtime.mkdir(parents=True, exist_ok=True)
    config = {"enabled": bool(enabled), "hostname": name, "url": "http://" + name + "/",
              "backend": "127.0.0.1:" + str(backend), "revision": secrets.token_hex(12)}
    with tempfile.NamedTemporaryFile(mode="w", dir=runtime, prefix=".lan-config-", delete=False) as out:
        temp = Path(out.name)
        try:
            json.dump(config, out)
            out.flush()
            os.fsync(out.fileno())
            os.replace(temp, runtime / "lan-config.json")
        finally:
            temp.unlink(missing_ok=True)
    return config


def read_configuration(runtime, backend):
    off = {"enabled": False, "hostname": "sketos.local", "revision": ""}
    try:
        path = runtime / "lan-config.json"
        if path.stat().st_size > 4096:
            return off
        config = json.loads(path.read_text())
        if type(config.get("enabled")) is not bool or config.get("backend") != "127.0.0.1:" + str(backend):
            return off
        name = config.get("hostname") or config.get("url", "").removeprefix("http://").removesuffix("/")
        name = hostname(name)
        if config.get("url") != "http://" + name + "/":
            return off
        return {**config, "hostname": name}
    except (OSError, ValueError, TypeError, AttributeError):
        return off


def approved_job(args):
    try:
        for path in (INSTALL, CAPABILITY, INSTALL / "gateway.py", PLIST):
            info = path.lstat()
            if info.st_uid != 0 or stat.S_ISLNK(info.st_mode) or info.st_mode & 0o022:
                return False
        expected = {"protocol": PROTOCOL, "uid": os.getuid(), "repo": str(Path(args.repo).resolve()),
                    "port": args.port, "code": hashlib.sha256((INSTALL / "gateway.py").read_bytes()).hexdigest()}
        if json.loads(CAPABILITY.read_text()) != expected:
            return False
        return subprocess.run(["/bin/launchctl", "print", "system/" + LABEL], capture_output=True, timeout=5).returncode == 0
    except (OSError, ValueError, subprocess.SubprocessError):
        return False


def install(args):
    if sys.platform != "darwin" or os.geteuid() != 0 or args.uid <= 0:
        raise ValueError("Native administrator authorization is required")
    owner = pwd.getpwuid(args.uid)
    repo = Path(args.repo).resolve(strict=True)
    if repo.stat().st_uid != args.uid or not (repo / "scripts/dev.py").is_file():
        raise ValueError("Expected the development user's Sketos checkout")
    name = hostname(args.hostname)
    port = args.port
    if not 1024 <= port <= 65535:
        raise ValueError("Backend must be an unprivileged port")
    # Use the known root-owned system parent, and refuse symlink/reowned installation dirs.
    for parent in (Path("/Library"), Path("/Library/Application Support"), PLIST.parent):
        info = parent.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022:
            raise ValueError("Unsafe system installation directory")
    INSTALL.mkdir(mode=0o755, exist_ok=True)
    info = INSTALL.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022:
        raise ValueError("Unsafe development gateway directory")
    # Only this dev job is replaced. The installed Sketos service is independent.
    subprocess.run(["/bin/launchctl", "bootout", "system/" + LABEL], capture_output=True)
    atomic_root_file(INSTALL / "gateway.py", Path(__file__).read_bytes())
    job = {
        "Label": LABEL,
        "ProgramArguments": ["/usr/bin/python3", str(INSTALL / "gateway.py"), "--serve",
                             "--hostname", name, "--port", str(port), "--repo", str(repo)],
        "UserName": owner.pw_name,
        "GroupName": __import__("grp").getgrgid(owner.pw_gid).gr_name,
        "RunAtLoad": True,
        "KeepAlive": True,
        "ThrottleInterval": 10,
        "Sockets": {"HTTP": {"SockServiceName": "80", "SockFamily": "IPv4",
                               "SockType": "stream", "SockNodeName": "0.0.0.0"}},
        "ProcessType": "Background",
        "Umask": 0o077,
    }
    atomic_root_file(PLIST, plistlib.dumps(job))
    subprocess.run(["/bin/launchctl", "bootstrap", "system", str(PLIST)], check=True)
    atomic_root_file(CAPABILITY, json.dumps({"protocol": PROTOCOL, "uid": args.uid, "repo": str(repo),
                    "port": port, "code": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}).encode())


def activate_socket():
    lib = ctypes.CDLL(None, use_errno=True)
    fds = ctypes.POINTER(ctypes.c_int)()
    count = ctypes.c_size_t()
    activate = lib.launch_activate_socket
    activate.argtypes = [ctypes.c_char_p, ctypes.POINTER(ctypes.POINTER(ctypes.c_int)), ctypes.POINTER(ctypes.c_size_t)]
    activate.restype = ctypes.c_int
    error = activate(b"HTTP", ctypes.byref(fds), ctypes.byref(count))
    if error:
        raise OSError(error, os.strerror(error))
    try:
        if count.value != 1:
            raise ValueError("Expected one IPv4 listener")
        return socket.socket(fileno=fds[0])
    finally:
        lib.free.argtypes = [ctypes.c_void_p]
        lib.free(fds)


def handler(name, backend, token, settings=None):
    if settings is None:
        settings = lambda: {"enabled": True, "hostname": name}
    class Gateway(BaseHTTPRequestHandler):
        # One request per connection prevents ambiguous framing across requests.
        protocol_version = "HTTP/1.0"
        def setup(self):
            self.request.settimeout(20)
            super().setup()

        def log_message(self, *args):
            pass  # Never log paths, setup links, cookies, passwords or bearer keys.

        def do_GET(self):
            self.forward()

        do_POST = do_GET
        do_HEAD = do_GET
        do_OPTIONS = do_GET
        do_PUT = do_GET
        do_DELETE = do_GET
        do_PATCH = do_GET

        def forward(self):
            config = settings()
            if not config.get("enabled"):
                self.send_error(403, "LAN access is disabled")
                return
            name = config["hostname"]
            self.connection.settimeout(20)
            hosts = self.headers.get_all("Host", [])
            origins = self.headers.get_all("Origin", [])
            lengths = self.headers.get_all("Content-Length", [])
            if (not ipaddress.ip_address(self.client_address[0]).is_private
                    or len(hosts) != 1 or hosts[0].lower() not in (name, name + ":80")
                    or len(origins) > 1 or (origins and origins[0] not in ("http://" + name, "http://" + name + ":80"))
                    or not self.path.startswith("/") or self.path.startswith("//")
                    or self.headers.get("Transfer-Encoding") or self.headers.get("Upgrade")
                    or len(lengths) > 1):
                self.send_error(403)
                return
            if lengths and not re.fullmatch(r"[0-9]{1,9}", lengths[0]):
                self.send_error(400)
                return
            size = int(lengths[0]) if lengths else 0
            if size > MAX_BODY:
                self.send_error(413)
                return
            body = self.rfile.read(size)
            if len(body) != size:
                self.send_error(400)
                return
            connection_fields = {s.strip().lower() for s in self.headers.get("Connection", "").split(",")}
            headers = {}
            for key, value in self.headers.items():
                lower = key.lower()
                if lower not in HOP | connection_fields | {"host", "origin", "content-length", "forwarded", "x-forwarded-for", "x-hearth-peer", "x-hearth-proxy"}:
                    headers[key] = value
            headers["Host"] = "127.0.0.1:" + str(backend)
            if origins:
                headers["Origin"] = "http://" + headers["Host"]
            headers["Content-Length"] = str(size)
            headers["X-Hearth-Peer"] = self.client_address[0]
            headers["X-Hearth-Proxy"] = token
            upstream = http.client.HTTPConnection("127.0.0.1", backend, timeout=180)
            started = False
            try:
                upstream.request(self.command, self.path, body, headers)
                response = upstream.getresponse()
                self.send_response(response.status)
                for key, value in response.getheaders():
                    if key.lower() not in HOP | {"server", "date"}:
                        self.send_header(key, value)
                self.end_headers()
                started = True
                if self.command != "HEAD":
                    while True:
                        data = response.read(64 * 1024)
                        if not data:
                            break
                        self.wfile.write(data)
            except (OSError, ValueError, http.client.HTTPException):
                if not started:
                    self.send_error(502, "Development server is restarting; try again shortly")
                self.close_connection = True
            finally:
                upstream.close()
    return Gateway


def advertise(runtime, backend):
    process = None
    current = None
    resolved_at = 0
    ready = False
    address = None
    try:
        while True:
            try:
                config = read_configuration(runtime, backend)
                if not config["enabled"]:
                    if process is not None:
                        process.terminate()
                        process.wait(timeout=5)
                        process = None
                    current = None
                    ready = False
                    (runtime / "lan.json").unlink(missing_ok=True)
                else:
                    name = config["hostname"]
                    if time.monotonic() - resolved_at > 10 or current is None or current[0] != name:
                        address = lan_address()
                    key = (name, address)
                    if key != current or process is None or process.poll() is not None:
                        if process is not None:
                            process.terminate()
                            process.wait(timeout=5)
                        process = subprocess.Popen(["/usr/bin/dns-sd", "-P", "Sketos Development", "_http._tcp", "local.", "80", name + ".", address, "path=/"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                        current = key
                        ready = False
                        resolved_at = 0
                    if time.monotonic() - resolved_at > 10:
                        resolved = subprocess.check_output(["/usr/bin/dscacheutil", "-q", "host", "-a", "name", name], text=True, timeout=4)
                        ready = address in re.findall(r"ip_address: (\S+)", resolved)
                        resolved_at = time.monotonic()
                    if process.poll() is None:
                        (runtime / "lan.json").write_text(json.dumps({**config, "address": address, "ready": ready}))
            except (OSError, ValueError, subprocess.SubprocessError, AttributeError):
                current = None
            time.sleep(1)
    finally:
        if process is not None:
            process.terminate()


def serve(args):
    if os.geteuid() == 0:
        raise ValueError("The HTTP gateway must never run as root")
    name = hostname(args.hostname)
    runtime = Path(args.repo) / "target/dev"
    runtime.mkdir(parents=True, exist_ok=True)
    token_path = runtime / "lan-token"
    try:
        fd = os.open(token_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w") as out:
            out.write(secrets.token_urlsafe(32))
    except FileExistsError:
        pass
    token = token_path.read_text().strip()
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler(name, args.port, token, lambda: read_configuration(runtime, args.port)), bind_and_activate=False)
    server.socket.close()
    server.socket = activate_socket()
    server.server_address = server.socket.getsockname()
    server.socket.setblocking(True)
    threading.Thread(target=advertise, args=(runtime, args.port), daemon=True).start()
    server.serve_forever()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hostname", default="sketos")
    parser.add_argument("--port", type=int, default=8788)
    parser.add_argument("--repo", default=str(Path(__file__).resolve().parent.parent))
    parser.add_argument("--install", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--uid", type=int, default=os.getuid(), help=argparse.SUPPRESS)
    parser.add_argument("--disable", action="store_true", help="Disable only the development LAN gateway")
    parser.add_argument("--serve", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    hostname(args.hostname)
    if args.install:
        install(args)
    elif args.serve:
        serve(args)
    else:
        if sys.platform != "darwin" or os.geteuid() == 0:
            parser.error("Enable from your normal macOS user account")
        # Check backend before prompting; approval never starts or changes the backend.
        if not args.disable:
            with socket.create_connection(("127.0.0.1", args.port), timeout=3):
                pass
        if not approved_job(args):
            command = shlex.join(["/usr/bin/python3", str(Path(__file__).resolve()), "--install", "--uid", str(os.getuid()), "--hostname", args.hostname, "--port", str(args.port), "--repo", str(Path(args.repo).resolve())])
            escaped = command.replace("\\", "\\\\").replace('"', '\\"')
            subprocess.run(["/usr/bin/osascript", "-e", 'do shell script "' + escaped + '" with administrator privileges with prompt "Allow Sketos to set up its development network service? Future LAN changes will use this approved service."'], check=True, timeout=180)
        runtime = Path(args.repo) / "target/dev"
        config = write_configuration(runtime, hostname(args.hostname), args.port, not args.disable)
        if not args.disable:
            # Give Bonjour time to announce a changed hostname before the browser follows it.
            for _ in range(50):
                try:
                    live = json.loads((runtime / "lan.json").read_text())
                    if live.get("revision") == config["revision"] and live.get("ready"):
                        break
                except (OSError, ValueError):
                    pass
                time.sleep(.1)
        if args.disable:
            (runtime / "lan.json").unlink(missing_ok=True)
            print("Development LAN access disabled")
        else:
            print("Development LAN address: http://" + hostname(args.hostname) + "/")



if __name__ == "__main__":
    main()
