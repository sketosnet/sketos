#!/usr/bin/env python3
"""Copy active Vault media in resumable batches for Sketos's normal scan queue."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import time
import unicodedata

GIB = 1024 ** 3
SUPPORTED = {".jpg", ".jpeg", ".heic", ".heif", ".png", ".gif", ".webp",
             ".avif", ".tif", ".tiff", ".dng", ".cr2", ".nef", ".arw",
             ".mov", ".mp4", ".m4v", ".webm", ".mkv", ".avi", ".aae", ".xmp"}


def snapshot(database, package):
    db = sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)
    db.row_factory = sqlite3.Row
    db.execute("BEGIN")
    try:
        query = "SELECT id,hash,name,original,size,extension,kind FROM assets"
        rows = [dict(row) for row in db.execute(query + " WHERE deleted_at IS NULL AND status='ready' AND kind IN ('photo','video') ORDER BY id")]
        media = {row["id"]: row for row in rows}
        pairs = list(map(tuple, db.execute("SELECT photo_id,video_id FROM live_photo_pairs")))
        links = []
        for sidecar, target in db.execute("SELECT sidecar_id,asset_id FROM photo_sidecar_links ORDER BY sidecar_id,asset_id"):
            if target not in media or media[target]["kind"] != "photo":
                continue
            row = db.execute(query + " WHERE id=? AND deleted_at IS NULL AND status IN ('ready','preserved')", (sidecar,)).fetchone()
            if row is None or row["extension"].lower() not in {".aae", ".xmp"}:
                continue
            if sidecar not in media:
                media[sidecar] = dict(row)
                media[sidecar]["kind"] = "sidecar"
            links.append([sidecar, target])
        for row in media.values():
            if (not re.fullmatch(r"[a-f0-9]{64}", row["hash"]) or
                    row["extension"].lower() not in SUPPORTED or row["size"] <= 0):
                raise ValueError("Unsupported or invalid original in snapshot")
        package.mkdir(mode=0o700, parents=True, exist_ok=False)
        with (package / "catalog.json").open("x") as f:
            json.dump({"media": media, "pairs": pairs, "links": links}, f)
        inventory = "".join(f'{r["hash"]} {r["kind"]} {r["size"]}\n' for r in sorted(media.values(), key=lambda r: r["hash"])).encode("ascii")
        (package / "inventory").write_bytes(inventory)
        print(f"Prepared {len(rows):,} photos and videos and {len(media)-len(rows):,} linked sidecars", flush=True)
    finally:
        db.close()


def file_name(row):
    base = unicodedata.normalize("NFC", Path(row["name"]).stem)
    base = "".join("_" if c in '/\\:*?"<>|' or unicodedata.category(c) == "Cc" else c for c in base)
    base = base.encode("utf-8")[:160].decode("utf-8", "ignore").strip(" .") or "Original"
    return base + row["extension"].lower()


def groups(catalog, matched, trashed):
    media = catalog["media"]
    parents = {key: key for key in media}

    def root(key):
        while parents[key] != key:
            parents[key] = parents[parents[key]]
            key = parents[key]
        return key

    for left, right in catalog["pairs"] + catalog["links"]:
        if left in media and right in media:
            parents[root(left)] = root(right)

    for sidecar, target in catalog["links"]:
        # A new companion needs a scan of its original in the same folder.
        # Sketos discards the repeated original by hash and retains its alias.
        if media[sidecar]["hash"] not in matched and media[target]["hash"] not in trashed:
            matched.discard(media[target]["hash"])
    grouped = {}
    seen = set()
    for key, row in media.items():
        if row["hash"] in matched or row["hash"] in seen:
            continue
        if row["kind"] == "sidecar":
            targets = [target for sidecar, target in catalog["links"] if sidecar == key]
            if not any(media[target]["hash"] not in trashed for target in targets):
                continue
        seen.add(row["hash"])
        grouped.setdefault(root(key), []).append(row)
    # Keep stills and their Live Photo companions together, then copy the
    # remaining videos from smallest to largest so low space leaves fewer gaps.
    return sorted(grouped.values(), key=lambda g: (
        not any(r["kind"] == "photo" for r in g),
        sum(r["size"] for r in g), g[0]["id"]))


def batches(groups):
    batch = []
    count = total = 0
    for group in groups:
        group_bytes = sum(r["size"] for r in group)
        if batch and (count + len(group) > 500 or total + group_bytes > 3 * GIB):
            yield batch
            batch, count, total = [], 0, 0
        batch.append(group)
        count += len(group)
        total += group_bytes
    if batch:
        yield batch


def source_file(root, original):
    rel = Path(original)
    if rel.is_absolute() or ".." in rel.parts or not rel.parts or rel.parts[0] != "originals":
        raise ValueError("Unexpected source path")
    source = root / rel
    if source.resolve() != source or not source.is_file():
        raise ValueError("Source missing or linked")
    return source


def verified_copy(source, dest, row):
    # The entire batch lives outside Photos until its ready marker is created.
    # A crash before publication can leave incomplete files in this directory.
    if dest.is_symlink():
        raise ValueError("Unexpected destination link")
    if dest.exists():
        with dest.open("rb") as f:
            if dest.stat().st_size == row["size"] and hashlib.file_digest(f, "sha256").hexdigest() == row["hash"]:
                return
        # Only a file in our unpublished batch can be retried.
        dest.unlink()
    if source.stat().st_size != row["size"]:
        raise ValueError("Vault source size changed")
    check = hashlib.sha256()
    with source.open("rb") as src, dest.open("xb") as out:
        while block := src.read(1024 * 1024):
            check.update(block)
            out.write(block)
        out.flush()
        os.fsync(out.fileno())
    if check.hexdigest() != row["hash"] or dest.stat().st_size != row["size"]:
        raise ValueError("Copied original failed verification")


def marker(path):
    if not path.exists():
        with path.open("xb") as f:
            f.write(b"1\n")


def wait_for_capacity(control, path, amount, reserve, music_ready):
    waiting = False
    while True:
        required = 15 * GIB if music_ready and music_ready.exists() else reserve
        if shutil.disk_usage(path).free >= required + amount:
            return
        if (control / "stop").exists():
            raise RuntimeError("Migration stopped")
        if not waiting:
            print(f"Waiting for space, keeping {required/GIB:.0f} GiB free", flush=True)
            waiting = True
        time.sleep(60)


def transfer(root, package, originals, reserve, music_ready=None):
    inventory = (package / "inventory").read_bytes()
    digest = hashlib.sha256(inventory).hexdigest()
    control = originals / (".vault-photos-" + digest)
    if control.is_symlink():
        raise ValueError("Unexpected control directory link")
    control.mkdir(mode=0o700, exist_ok=True)
    manifest = control / "inventory"
    if not manifest.exists():
        with manifest.open("xb") as out:
            out.write(inventory)
    elif manifest.read_bytes() != inventory:
        raise ValueError("Inventory changed")
    print("Waiting for Sketos to finish the existing scan and compare checksums", flush=True)
    while not (control / "plan.json").exists():
        if (control / "stop").exists():
            raise RuntimeError("Migration stopped")
        time.sleep(5)
    plan = json.loads((control / "plan.json").read_bytes())
    catalog = json.loads((package / "catalog.json").read_bytes())
    selected = groups(catalog, set(plan["matched"]), set(plan.get("trashed", [])))
    total = sum(r["size"] for g in selected for r in g)
    count = sum(len(g) for g in selected)
    print(f"Matched {len(plan['matched']):,} checksums. Need to stage {count:,} files ({total/GIB:.1f} GiB).", flush=True)
    print(f"Free space {shutil.disk_usage(originals).free/GIB:.1f} GiB, reserve {reserve/GIB:.0f} GiB", flush=True)
    done = copied = 0
    for number, batch in enumerate(batches(selected), 1):
        name = f"batch-{number:05}"
        batch_group_count = sum(len(g) for g in batch)
        batch_bytes = sum(r["size"] for g in batch for r in g)
        if (control / (name + ".ready")).exists():
            done += batch_group_count
            copied += batch_bytes
            continue
        folder = control / name
        if not folder.exists():
            wait_for_capacity(control, originals, batch_bytes, reserve, music_ready)
        folder.mkdir(exist_ok=True)
        if folder.is_symlink():
            raise ValueError("Unexpected batch link")
        # Pack unrelated originals into the same directory where their stems
        # are distinct. Keep paired photos, movies and sidecars together.
        buckets = []
        for group in batch:
            names = [file_name(r) for r in group]
            stems = {unicodedata.normalize("NFD", Path(n).stem).casefold() for n in names}
            bucket = next((i for i, used in enumerate(buckets) if not used & stems), len(buckets))
            if bucket == len(buckets):
                buckets.append(set())
            buckets[bucket].update(stems)
            sub = folder / f"set-{bucket:04}"
            sub.mkdir(exist_ok=True)
            if sub.is_symlink():
                raise ValueError("Unexpected set link")
            used_names = set()
            for row, name_for_file in zip(group, names):
                if (control / "stop").exists():
                    raise RuntimeError("Migration stopped")
                if name_for_file.casefold() in used_names:
                    name_for_file = row["id"] + "-" + name_for_file
                used_names.add(name_for_file.casefold())
                dest = sub / name_for_file
                if not dest.exists():
                    wait_for_capacity(control, originals, row["size"], reserve, music_ready)
                verified_copy(source_file(root, row["original"]), dest, row)
                done += 1
                copied += row["size"]
                if done % 100 == 0 or done == count:
                    print(time.strftime("%T"), f"{done:,}/{count:,} files, {copied/GIB:.2f}/{total/GIB:.2f} GiB", flush=True)
        marker(control / (name + ".ready"))
        print(time.strftime("%T"), name, "ready for Sketos scan", flush=True)
    marker(control / "copy-complete")
    print("Copy complete. Sketos will finish the queued batches.", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    actions = parser.add_mutually_exclusive_group(required=True)
    actions.add_argument("--prepare", type=Path)
    actions.add_argument("--originals", type=Path)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--reserve-gib", type=int, default=40)
    parser.add_argument("--music-ready", type=Path)
    args = parser.parse_args()
    if args.prepare:
        snapshot(args.prepare, args.package)
    else:
        if args.source is None:
            parser.error("--source is required for copying")
        transfer(args.source.resolve(), args.package, args.originals, args.reserve_gib * GIB, args.music_ready)
