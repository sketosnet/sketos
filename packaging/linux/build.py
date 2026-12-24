#!/usr/bin/env python3
"""Build a native Debian package from already tested Linux release binaries."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
ASSETS = ROOT / "packaging/linux"
CONTACT = os.environ.get("HEARTH_MAINTAINER_EMAIL", "sketosnet@users.noreply.github.com")
if not re.fullmatch(r"[A-Za-z0-9._+-]+@[A-Za-z0-9.-]+", CONTACT):
    raise ValueError("Invalid maintainer email")
BINS = ("hearth-server", "hearth-recover", "hearth-storage")


def storage_contract(root=ROOT):
    # Deliberately conservative: even unversioned storage implementation changes
    # require migration review. UI/network-only releases remain interchangeable.
    files = ["src/core-format.txt", "src/schema.sql", "src/core.rs", "src/workspace.rs"]
    files += sorted(str(p.relative_to(root)) for p in (root / "src/workspace").rglob("*.rs"))
    digest = hashlib.sha256()
    for name in files:
        digest.update(name.encode() + b"\0" + hashlib.sha256((root / name).read_bytes()).digest())
    return digest.hexdigest()


def copy(source, dest, mode=0o644):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, dest)
    dest.chmod(mode)


def stage_package(dest, binaries, version, architecture, dependencies, contract):
    control = dest / "DEBIAN"
    control.mkdir(parents=True)
    (control / "control").write_text(
        f"Package: sketos\nVersion: {version}\nArchitecture: {architecture}\n"
        f"Maintainer: Sketos maintainers <{CONTACT}>\n"
        "Conflicts: hearth\n"
        "Suggests: python3-pampy\n"
        f"Depends: {dependencies}, passwd, util-linux, python3, gpgv, apt, systemd, ffmpeg, libimage-exiftool-perl, libheif-examples, libheif-plugin-libde265\n"
        "Section: net\nPriority: optional\nHomepage: https://github.com/sketosnet/sketos\n"
        "Description: Sketos household server\n"
        " Release binaries with a private systemd service and explicit signed updates.\n"
    )
    for name in BINS:
        copy(binaries / name, dest / "usr/lib/hearth" / name, 0o755)
    (dest / "usr/bin").mkdir(parents=True, exist_ok=True)
    (dest / "usr/bin/hearth").symlink_to("../lib/hearth/hearth-server")
    (dest / "usr/lib/hearth/release.json").write_text(json.dumps({
        "channel": "Debian package", "version": version, "previous": None,
        "commit": f"{version} ({os.environ.get('HEARTH_BUILD_COMMIT', 'local build')})",
    }) + "\n")
    for unit in ["hearth-accounts.socket", "hearth-accounts@.service"]:
        copy(ASSETS / unit, dest / "usr/lib/systemd/system" / unit)
    copy(ASSETS / "accounts.py", dest / "usr/lib/hearth/accounts.py")
    copy(ASSETS / "hearth.pam", dest / "etc/pam.d/hearth")
    copy(ASSETS / "hearth.service", dest / "usr/lib/systemd/system/hearth.service")
    copy(ASSETS / "service.conf", dest / "etc/hearth/service.conf")
    (control / "conffiles").write_text("/etc/hearth/service.conf\n")
    copy(ASSETS / "check-ready.py", dest / "usr/lib/hearth/check-ready", 0o755)
    copy(ASSETS / "install-release.py", dest / "usr/sbin/hearth-install-release", 0o755)
    copy(ROOT / "LICENSE", dest / "usr/share/doc/sketos/copyright")
    copy(ROOT / "docs/linux.md", dest / "usr/share/doc/sketos/linux.md")
    manifest = dest / "usr/share/hearth/storage-contract"
    manifest.parent.mkdir(parents=True)
    manifest.write_text(contract + "\n")
    for name in ("preinst", "postinst", "prerm", "postrm"):
        script = control / name
        script.write_text((ASSETS / name).read_text().replace("@CONTRACT@", contract))
        script.chmod(0o755)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="Immutable Debian version, e.g. 0.9.0~preview.1-1")
    parser.add_argument("--binaries", type=Path, default=ROOT / "target/release")
    parser.add_argument("--output", type=Path, default=ROOT / "target/packages")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9][a-zA-Z0-9.+~:-]*", args.version):
        parser.error("invalid Debian package version")
    subprocess.run(["dpkg", "--validate-version", args.version], check=True)
    architecture = subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
    machine = {"amd64": 62, "arm64": 183}.get(architecture)
    if machine is None:
        parser.error("only native amd64 and arm64 Linux builds are packaged")
    for name in BINS:
        binary = args.binaries / name
        with binary.open("rb") as stream:
            header = stream.read(20)
        if (header[:6] != b"\x7fELF\x02\x01" or int.from_bytes(header[18:20], "little") != machine):
            parser.error(f"{binary}: expected a native 64-bit Linux ELF binary")
        subprocess.run([str(binary.resolve()), "--help"], check=True, stdout=subprocess.DEVNULL)
    args.output.mkdir(parents=True, exist_ok=True)
    if (args.output / "release.json").exists():
        raise RuntimeError("output already contains a release manifest; use a fresh output directory")
    contract = storage_contract()
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        (work / "debian").mkdir()
        (work / "debian/control").write_text(
            "Source: sketos\nSection: net\nPriority: optional\n"
            f"Maintainer: Sketos maintainers <{CONTACT}>\n\n"
            "Package: sketos\nArchitecture: any\nDescription: Sketos household server\n"
        )
        command = ["dpkg-shlibdeps", "-O"] + ["-e" + str((args.binaries / b).resolve()) for b in BINS]
        dependencies = subprocess.check_output(command, cwd=work, text=True).strip().removeprefix("shlibs:Depends=")
        if not dependencies or "\n" in dependencies:
            raise RuntimeError("unexpected shared-library dependencies")
        stage = work / "package"
        stage_package(stage, args.binaries, args.version, architecture, dependencies, contract)
        package = args.output / f"sketos_{args.version}_{architecture}.deb"
        if package.exists():
            raise RuntimeError("release already exists; choose a new version, never replace a release")
        subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", str(stage), str(package)], check=True)
    release = {
        "format": 1, "package": package.name, "version": args.version,
        "architecture": architecture, "storage_contract": contract,
        "size": package.stat().st_size, "sha256": hashlib.sha256(package.read_bytes()).hexdigest(),
    }
    # One directory per version/architecture prevents ambiguous signed manifests.
    manifest = args.output / "release.json"
    if manifest.exists():
        raise RuntimeError("output already contains a release manifest; use a fresh output directory")
    manifest.write_text(json.dumps(release, indent=2, sort_keys=True) + "\n")
    print(package)
    print("Sign release.json with the dedicated release key after reviewing the tested build.")


if __name__ == "__main__":
    main()
