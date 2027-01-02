"""Run the worked month in a private, temporary household. Never use a real book."""
import http.client
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import uuid

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / "target/debug/hearth-server"


def seed(url, token, password):
    def post(path, **body):
        client = http.client.HTTPConnection(url.removeprefix("http://"), timeout=30)
        try:
            client.request("POST", "/" + path, json.dumps(body), headers={
                "Authorization": "Bearer " + token, "Content-Type": "application/json", "Origin": url
            })
            response = client.getresponse()
            if response.status != 200:
                raise RuntimeError(f"Demo initialization failed on {path} ({response.status})")
            return json.loads(response.read())
        finally:
            client.close()

    token = post("api/claim", name="Demo household", user="alex", password=password)["token"]
    post("api/set-app", app="finances", enabled=True)
    token = post("api/launch", app="finances")["token"]
    version = 0

    def add(action, **args):
        nonlocal version
        result = post("finances-api", action=action, request=str(uuid.uuid4()), version=version, **args)
        version = result["book"]["version"]
        return result["result"]

    def account(kind, name, amount, **extra):
        return add("account", name=name, kind=kind, date="2027-01-01", amount=amount, **extra)["id"]

    bank = account("checking", "Checking", 240000)
    savings = account("savings", "Savings", 300000)
    wallet = account("wallet", "Vinted wallet", 0)
    card = account("card", "Everyday card", 42000)
    mortgage = account("mortgage", "Mortgage", 23400000)
    account("home", "Home", 38000000, debt=mortgage)
    account("retirement", "Work 401(k)", 4620000)
    account("retirement", "Roth IRA", 1280000)

    def entry(day, kind, name, source, amount, target, **extra):
        if kind == "transfer":
            extra["other"] = target
        elif isinstance(target, list):
            extra["split"] = target
        else:
            extra["split"] = [dict(account=target, amount=amount)]
        return add("post", kind=kind, name=name, date=f"2027-01-{day:02d}",
                   account=source, amount=amount, **extra)["id"]

    entry(3, "income", "Payday", bank, 210000, "pay")
    entry(4, "expense", "January rent", bank, 135000, "rent")
    entry(6, "expense", "Market basket", card, 8640, "groceries")
    entry(8, "transfer", "Move to savings", bank, 30000, savings)
    original = entry(10, "expense", "Corner store", card, 6450, [
        dict(account="groceries", amount=4950), dict(account="household", amount=1500)
    ])
    entry(12, "refund", "Corner store refund", card, 1000, "household", related=original)
    entry(13, "income", "Jacket sold", wallet, 4500, "sales")
    entry(13, "income", "Shoes sold", wallet, 3500, "sales")
    entry(14, "expense", "Shirt", wallet, 2000, "clothing")
    entry(15, "transfer", "Vinted payout", wallet, 6000, bank)
    entry(16, "transfer", "Card payment", bank, 20000, card)
    add("import", account=bank, rows=[dict(date="2027-01-17", name="Green Market", amount=-3875)])


def main():
    if not BINARY.is_file():
        raise SystemExit("Build the preview first with cargo build --locked --bin hearth-server")
    temp = ROOT / ".hearth"
    temp.mkdir(mode=0o700, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=temp, prefix="finances-demo-") as directory:
        core = Path(directory) / "core"
        env = {**os.environ, "HEARTH_DEV_ASSETS": "1", "SKETOS_PLAID_CONFIG": ""}
        with subprocess.Popen(
            [str(BINARY), "--data", str(core), "--port", "0", "--init"],
            cwd=ROOT, stdout=subprocess.PIPE, text=True, env=env
        ) as server:
            try:
                server.stdout.readline()
                url = server.stdout.readline().strip().rstrip("/")
                if not url.startswith("http://127.0.0.1:"):
                    raise RuntimeError("Expected a new loopback development server")
                token = (core / "setup-link").read_text().strip().split("#")[1]
                password = secrets.token_urlsafe(18)
                seed(url, token, password)
                login = Path(directory) / "sign-in.txt"
                with login.open("x") as f:
                    os.fchmod(f.fileno(), 0o600)
                    f.write(f"Disposable Finances demo only\n{url}/apps/finances\nUsername  alex\nPassword  {password}\n")
                print(f"January 2027 demo at {url}/apps/finances\nPrivate demo login in {login}", flush=True)
                print("Use synthetic data only. Ctrl+C stops the demo and deletes its book.", flush=True)
                server.wait()
            except KeyboardInterrupt:
                pass
            finally:
                server.terminate()


if __name__ == "__main__":
    main()
