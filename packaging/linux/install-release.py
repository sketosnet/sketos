#!/usr/bin/python3
"""Install an explicitly selected signed Sketos release; never downloads or builds."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile

KEYRING = Path("/etc/hearth/release-keyring.gpg")
DEPLOY = Path("/var/lib/hearth-deploy")
LIMIT = 512 * 1024 * 1024


def private_copy(source, dest, limit):
    """Copy untrusted incoming files into root's private staging, without links."""
    fd = os.open(source, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as src, dest.open("xb") as target:
        info = os.fstat(src.fileno())
        if not stat.S_ISREG(info.st_mode) or not 0 < info.st_size <= limit:
            raise ValueError("expected a bounded, nonempty regular file")
        remaining = limit
        while block := src.read(min(1024 * 1024, remaining + 1)):
            remaining -= len(block)
            if remaining < 0:
                raise ValueError("incoming file exceeded its limit")
            target.write(block)
        target.flush()
        os.fsync(target.fileno())


def verify(incoming, staging, keyring):
    for name in ("release.json", "release.json.asc"):
        private_copy(incoming / name, staging / name, 128 * 1024)
    # No package content is read or executed until a signature from pinned trust
    # succeeds. No embedded key, network key lookup, or checksum-only fallback.
    subprocess.run([
        "gpgv", "--keyring", str(keyring),
        str(staging / "release.json.asc"), str(staging / "release.json"),
    ], check=True)
    manifest = json.loads((staging / "release.json").read_text())
    required = {"format", "package", "version", "architecture", "storage_contract", "size", "sha256"}
    if not isinstance(manifest, dict) or set(manifest) != required or manifest["format"] != 1:
        raise ValueError("unsupported release manifest")
    for key in ("storage_contract", "sha256"):
        if not isinstance(manifest[key], str) or not re.fullmatch(r"[0-9a-f]{64}", manifest[key]):
            raise ValueError("invalid release digest")
    version, arch = manifest["version"], manifest["architecture"]
    if not isinstance(version, str) or not re.fullmatch(r"[0-9][a-zA-Z0-9.+~:-]*", version):
        raise ValueError("invalid version")
    if arch not in ("amd64", "arm64") or manifest["package"] != f"sketos_{version}_{arch}.deb":
        raise ValueError("invalid package name or architecture")
    size = manifest["size"]
    if type(size) is not int or not 0 < size <= LIMIT:
        raise ValueError("invalid package size")
    package = staging / manifest["package"]
    private_copy(incoming / manifest["package"], package, size)
    if package.stat().st_size != size or hashlib.sha256(package.read_bytes()).hexdigest() != manifest["sha256"]:
        raise ValueError("package size or SHA-256 mismatch")
    native = subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
    if native != arch:
        raise ValueError("release architecture does not match this server")
    fields = subprocess.check_output([
        "dpkg-deb", "--show", "--showformat=${Package}\n${Version}\n${Architecture}\n", str(package)
    ], text=True).splitlines()
    if fields != ["sketos", version, arch]:
        raise ValueError("package identity differs from its signed manifest")
    return manifest, package


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--rollback", action="store_true", help="Explicitly allow an older compatible signed release")
    args = parser.parse_args()
    if os.geteuid() != 0:
        parser.error("run this administrator command as root")
    os.umask(0o077)
    for path in (KEYRING.parent, KEYRING):
        try:
            info = path.lstat()
        except FileNotFoundError:
            parser.error("install the independently verified release keyring first; see /usr/share/doc/sketos/linux.md")
        if info.st_uid != 0 or info.st_mode & 0o022 or path.is_symlink():
            parser.error("release trust must be root-owned, nonlinked, and not group/world writable")
    if not KEYRING.is_file():
        parser.error("install the verified release keyring first; see /usr/share/doc/sketos/linux.md")
    if DEPLOY.is_symlink():
        parser.error("deployment directory must not be linked")
    DEPLOY.mkdir(mode=0o755, exist_ok=True)
    info = DEPLOY.stat()
    if info.st_uid != 0 or info.st_mode & 0o022:
        parser.error("unsafe deployment directory")
    lockfd = os.open(DEPLOY / "update.lock", os.O_CREAT | os.O_WRONLY | os.O_NOFOLLOW, 0o600)
    with os.fdopen(lockfd, "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        # /var/cache is outside service write access. APT's sandbox must be able
        # to read the final .deb, after verification, so staging is mode 0755.
        with tempfile.TemporaryDirectory(prefix="hearth-release-", dir="/var/cache") as folder:
            staging = Path(folder)
            manifest, package = verify(args.directory.resolve(), staging, KEYRING)
            contract = DEPLOY / "storage-contract"
            if contract.exists() and contract.read_text().strip() != manifest["storage_contract"]:
                parser.error("storage implementation changed; a reviewed migration is required")
            installed = subprocess.run([
                "dpkg-query", "--show", "--showformat=${Version}", "hearth"
            ], capture_output=True, text=True)
            if installed.returncode == 0:
                older = subprocess.run(["dpkg", "--compare-versions", manifest["version"], "lt", installed.stdout]).returncode == 0
                if older and not args.rollback:
                    parser.error("older release selected; use --rollback intentionally")
            staging.chmod(0o755)
            package.chmod(0o644)
            command = ["apt-get", "--no-remove", "--no-install-recommends"]
            if args.rollback:
                command.append("--allow-downgrades")
            # No -y: the operator reviews the package transaction before changes.
            subprocess.run(command + ["install", str(package)], check=True)
            print("Installed the selected verified release. Check: systemctl status hearth")


if __name__ == "__main__":
    main()
