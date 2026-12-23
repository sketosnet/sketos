#!/usr/bin/env python3
"""Snapshot and transfer Vault audiobooks without changing the source library."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import shutil
import sqlite3
import time

spec = importlib.util.spec_from_file_location("vault_music", Path(__file__).with_name("vault-music-import.py"))
base = importlib.util.module_from_spec(spec)
spec.loader.exec_module(base)


def contributor_names(value):
    return [name.strip() for name in re.split(r";|\s+&\s+|\s+and\s+", value) if name.strip()]


def part_tags(file):
    tags = json.loads(file["metadata_json"] or "{}").get("format", {}).get("tags", {})
    return {key.lower(): str(value).strip() for key, value in tags.items() if value}


def prepare(database, package):
    root = database.resolve().parents[1] / "audiobooks"
    db = sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)
    db.row_factory = sqlite3.Row
    db.execute("BEGIN")
    books, recordings, parts, assets = {}, [], [], {}
    def asset(path, destination, expected=None):
        source = base.source(root, path)
        if expected is None:
            with source.open("rb") as f:
                expected = hashlib.file_digest(f, "sha256").hexdigest()
        if not re.fullmatch("[a-f0-9]{64}", expected):
            raise ValueError("Invalid source checksum")
        if expected not in assets:
            assets[expected] = dict(hash=expected, source=path, path=destination, name=Path(destination).name, size=source.stat().st_size)
        return expected
    for book in db.execute("SELECT * FROM audiobook_books ORDER BY created_at,id"):
        files = db.execute("SELECT * FROM audiobook_files WHERE book_id=? AND status='ready' ORDER BY part_number,id", (book["id"],)).fetchall()
        if not files:
            continue
        key = (book["author"].strip().casefold(),book["title"].strip().casefold())
        if key not in books:
            books[key] = dict(id=book["id"],author=book["author"],title=book["title"],series="")
        group = books[key]
        number = 1 + sum(r["book"] == group["id"] for r in recordings)
        prior_versions = {r["version"].casefold() for r in recordings if r["book"] == group["id"]}
        edition_tags = set()
        for file in files:
            for tag,value in part_tags(file).items():
                if tag in {"edition","version","release_version"} and value:
                    edition_tags.add(value)
        version=base.safe(next(iter(edition_tags))) if len(edition_tags)==1 else f"Version {number}"
        if version.casefold() in prior_versions:
            version=f"{version} ({number})"
        folder = f"{base.safe(group['author'])}/{base.safe(group['title'])}/{version}"
        # Preserve the original narrator string. Only split separators which
        # normally identify different contributors; never infer from artists.
        narrators = contributor_names(book["narrator"] or "")
        art = next((f["artwork"] for f in files if f["artwork"]),None)
        cover = asset(art, folder + "/Cover" + Path(art).suffix.lower()) if art else None
        recordings.append(dict(id=book["id"],book=group["id"],version=version,year=book["year"],narrators=narrators,cover=cover))
        for i,f in enumerate(files,1):
            position=f["part_number"] or i
            title=(f["title"] or Path(f["name"]).stem).strip()
            dest=f"{folder}/{position:02} {base.safe(title,110)}{Path(f['original']).suffix.lower()}"
            audio=asset(f["original"],dest,f["hash"])
            chapters=json.loads(f["chapters_json"] or "[]")
            part = dict(id=f["id"],recording=book["id"],title=title,position=position,hash=audio,duration=f["duration"] or 0,chapters=chapters)
            tags = part_tags(f)
            explicit = f["narrator"] if "narrator" in f.keys() else ""
            for tag in ("narrator", "narrators", "reader", "read_by", "readby"):
                explicit = explicit or tags.get(tag, "")
            if explicit:
                part["narrators"] = contributor_names(explicit)
            parts.append(part)
    db.close()
    payload=dict(version=1,books=list(books.values()),recordings=recordings,parts=parts,files=list(assets.values()))
    package.mkdir(parents=True,mode=0o700,exist_ok=False)
    data=base.encode(payload)
    (package/"manifest").write_bytes(data)
    (package/"root").write_text(str(root))
    print(hashlib.sha256(data).hexdigest(),len(books),"books",len(parts),"parts",len(assets),"files",sum(a["size"] for a in assets.values()),flush=True)


def stage(package, originals, root=None):
    data=(package/"manifest").read_bytes()
    digest=hashlib.sha256(data).hexdigest()
    m=json.loads(data)
    root=root or Path((package/"root").read_text())
    folder=originals/(".vault-audiobooks-"+digest)
    if folder.is_symlink():raise ValueError("Unexpected staging link")
    folder.mkdir(mode=0o700,exist_ok=True)
    if (folder/"ready").exists():return
    base.copy_checked(package/"manifest",folder/"manifest",digest)
    done=0
    for i,a in enumerate(m["files"],1):
        if not re.fullmatch("[a-f0-9]{64}",a["hash"]):raise ValueError("Invalid asset")
        if shutil.disk_usage(folder).free < a["size"]+15*1024**3:raise ValueError("Reserve reached")
        base.copy_checked(base.source(root,a["source"]),folder/a["hash"],a["hash"])
        done+=a["size"]
        if i%10==0 or i==len(m["files"]):print(time.strftime("%T"),i,len(m["files"]),done,flush=True)
    (folder/"ready").touch(exist_ok=False)


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("package",type=Path)
    g=p.add_mutually_exclusive_group(required=True)
    g.add_argument("--prepare",type=Path)
    g.add_argument("--stage",type=Path)
    p.add_argument("--source",type=Path)
    args=p.parse_args()
    if args.prepare:prepare(args.prepare,args.package)
    else:stage(args.package,args.stage,args.source)
