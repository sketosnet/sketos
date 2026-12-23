#!/usr/bin/env python3
"""Rebuild checked-out Sketos on changes, keeping a separate persistent test store."""
import fcntl
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parent.parent
os.chdir(ROOT)
RUNTIME = ROOT / "target/dev"
RUNTIME.mkdir(parents=True, exist_ok=True)
LOCK = RUNTIME / "watcher.pid"


def snapshot():
    files = [ROOT / "Cargo.toml", ROOT / "Cargo.lock"]
    for directory in ("src",):
        files.extend(p for p in (ROOT / directory).rglob("*") if p.is_file())
    return tuple((str(p), p.stat().st_mtime_ns, p.stat().st_size) for p in sorted(files))


def stop(process):
    if process is not None and process.poll() is None:
        process.send_signal(signal.SIGINT)
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def main():
    lock = LOCK.open("a+")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        if sys.argv[1:] == ["--stop"]:
            lock.seek(0)
            os.kill(int(lock.read()), signal.SIGTERM)
            return
        raise SystemExit("Development watcher already running; see target/dev/watch.log")
    if sys.argv[1:] == ["--stop"]:
        print("Development watcher is already stopped.")
        return
    if sys.argv[1:]:
        raise SystemExit("Usage: python3 scripts/dev.py [--stop]")
    port = int(os.environ.get("HEARTH_DEV_PORT", "8788"))
    with socket.socket() as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        probe.bind(("127.0.0.1", port))
    lock.seek(0)
    lock.truncate()
    lock.write(str(os.getpid()))
    lock.flush()
    # Capture compiler and server output even when launched from an agent session.
    with (RUNTIME / "watch.log").open("a") as log:
        os.dup2(log.fileno(), 1)
        os.dup2(log.fileno(), 2)
    data = ROOT / ".hearth/dev/core"
    server = None
    build = None

    def shutdown(signum, frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, shutdown)
    signal.signal(signal.SIGINT, shutdown)
    env = dict(os.environ)
    env["HEARTH_DEV_ASSETS"] = "1"
    env.setdefault("MACOSX_DEPLOYMENT_TARGET", "12.3")
    env.setdefault("HEARTH_BUILD_COMMIT", subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip())
    env.setdefault("CARGO_TARGET_DIR", str(ROOT / "target"))
    binary = Path(env["CARGO_TARGET_DIR"]) / "debug/hearth-server"
    print(f"Development URL: http://127.0.0.1:{port}/", flush=True)
    print("Watching Rust and Cargo manifests; UI assets load from disk on refresh.", flush=True)
    previous = None
    try:
        while True:
            current = snapshot()
            if current != previous:
                time.sleep(0.3)  # Coalesce editor saves.
                previous = snapshot()
                print("Building debug server...", flush=True)
                build = subprocess.Popen(["cargo", "build", "--locked", "--bin", "hearth-server"], env=env)
                result = build.wait()
                build = None
                if result:
                    print("Build failed; previous server remains available. Save a fix to retry.", flush=True)
                    continue
                stop(server)
                args = [str(binary), "--data", str(data), "--port", str(port)]
                if not data.exists():
                    data.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
                    args.append("--init")
                server = subprocess.Popen(args, env=env)
                ready = False
                for _ in range(100):
                    if server.poll() is not None:
                        break
                    with socket.socket() as probe:
                        if probe.connect_ex(("127.0.0.1", port)) == 0:
                            ready = True
                            break
                    time.sleep(0.1)
                if ready:
                    print(f"Ready: http://127.0.0.1:{port}/ — refresh your browser.", flush=True)
                    print(f"First-time setup link: {data / 'setup-link'}", flush=True)
                else:
                    print("Server failed to become ready; see output above.", flush=True)
            time.sleep(0.5)
    except KeyboardInterrupt:
        print("Stopping development watcher.", flush=True)
    finally:
        stop(build)
        stop(server)
        lock.close()


if __name__ == "__main__":
    main()
