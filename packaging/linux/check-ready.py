#!/usr/bin/python3
"""Check the real loopback listener, not an authenticated household endpoint."""
import json
from pathlib import Path
import re
import subprocess
import time
import urllib.request

client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
settings = Path("/etc/hearth/service.conf").read_text().splitlines()
ports = [line.split("=", 1)[1] for line in settings if line.startswith("HEARTH_PORT=")]
if len(ports) != 1 or not re.fullmatch(r"[0-9]{1,5}", ports[0]) or not 1 <= int(ports[0]) <= 65535:
    raise SystemExit("Expected one valid HEARTH_PORT in /etc/hearth/service.conf")
port = ports[0]
for attempt in range(30):
    if subprocess.run(["systemctl", "is-active", "--quiet", "hearth.service"]).returncode == 0:
        try:
            with client.open(f"http://127.0.0.1:{port}/health", timeout=1) as response:
                report = json.loads(response.read(4096))
                pid = subprocess.check_output([
                    "systemctl", "show", "--property=MainPID", "--value", "hearth.service"
                ], text=True).strip()
                if (response.status == 200 and report.get("status") == "ready"
                        and str(report.get("pid")) == pid and pid != "0"):
                    break
        except (OSError, ValueError):
            pass
    time.sleep(1)
else:
    raise SystemExit("Sketos did not become ready within 30 attempts")
