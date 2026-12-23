"""One request per systemd socket connection. No command or path comes from the client."""
import grp
import json
import os
import pwd
import re
import subprocess
import sys

NAME = re.compile(r'[a-z][a-z0-9_-]{0,31}')
FAMILY = "family"


def directory():
    family = grp.getgrnam(FAMILY)
    if family.gr_gid < 1000:
        raise ValueError("reserved group")
    members = set(family.gr_mem)
    users = {a.pw_name: a.pw_uid for a in pwd.getpwall()
             if 1000 <= a.pw_uid < 60000 and NAME.fullmatch(a.pw_name)
             and (a.pw_name in members or a.pw_gid == family.gr_gid)}
    groups = {"Family": sorted(users)}
    for g in grp.getgrall():
        if g.gr_name.startswith("hearth-") and NAME.fullmatch(g.gr_name):
            groups[g.gr_name] = sorted(name for name in users if
                name in g.gr_mem or pwd.getpwnam(name).pw_gid == g.gr_gid)
    return {"users": users, "groups": groups}


def create(user, password):
    if len(password) < 12 or any(c in password for c in ":\r\n"):
        raise ValueError("invalid password")
    try:
        pwd.getpwnam(user)
    except KeyError:
        pass
    else:
        raise ValueError("existing account")
    if any(user in g.gr_mem for g in grp.getgrall()):
        raise ValueError("existing membership")
    # Never change an existing password. The account starts locked.
    subprocess.run(["/usr/sbin/useradd", "-M", "-U", "-G", FAMILY,
                    "-d", "/nonexistent", "-s", "/usr/sbin/nologin", "--", user],
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, check=True)
    subprocess.run(["/usr/sbin/chpasswd"], input=f"{user}:{password}\n".encode(),
                   stdout=subprocess.DEVNULL, check=True)


def handle(data):
    op, user, password = data["op"], data["user"], data["password"]
    result = directory()
    if op == "directory":
        return result
    if not NAME.fullmatch(user) or not password or "\x00" in password or len(password.encode()) > 128:
        raise ValueError("invalid credentials")
    if op == "create" and len(result["users"]) < 64:
        create(user, password)
        return directory()
    if op == "login" and user in result["users"]:
        import pam
        if pam.pam().authenticate(user, password, service="hearth"):
            return result
    raise ValueError("denied")


if __name__ == "__main__":
    try:
        # Read only the header so the unprivileged worker consumes its own payload.
        with os.fdopen(os.dup(0), "rb", buffering=0) as stream:
            payload = json.loads(stream.readline(8193))
        if payload.get("op") == "files":
            user = payload["user"]
            uid = directory()["users"][user]
            gid = grp.getgrnam(FAMILY).gr_gid
            if uid != payload["uid"] or "HEARTH_FAMILY_ROOT" not in os.environ:
                raise ValueError("wrong identity")
            os.setgroups([])
            os.setgid(gid)
            os.setuid(uid)
            os.execve("/usr/lib/hearth/hearth-server", ["hearth-server", "--family-worker"],
                      {"HEARTH_FAMILY_ROOT": os.environ["HEARTH_FAMILY_ROOT"]})
        print(json.dumps(handle(payload)))
    except Exception:
        # Never log input, PAM errors, or subprocess exceptions.
        sys.exit(1)
