#!/usr/bin/env python3
"""Build an offline, read-only Vault snapshot, then transfer only its live audio and artwork."""
import argparse
import base64
import collections
import hashlib
import json
import os
import re
import shutil
import sqlite3
import tempfile
import time
import unicodedata
import zlib
from pathlib import Path

def encode(value):
    return json.dumps(value,ensure_ascii=False,sort_keys=True,separators=(',',':')).encode()

def safe(value,limit=88):
    clean=re.sub(r'[<>:"/\\|?*\x00-\x1f\x7f-\x9f]', '_',unicodedata.normalize('NFC',str(value or '')))
    return clean.encode()[:limit].decode(errors='ignore').strip(' .') or 'Unknown'

def index(number):
    first=str(number or '').split('/')[0]
    return int(first) if first.isdecimal() and len(first)<6 else 0

def source(root,path):
    p=Path(path)
    if len(p.parts)!=2 or p.parts[0] not in ('originals','artwork') or p.name=='..':
        raise ValueError('Unexpected Vault path')
    f=root/p
    if f.parent.is_symlink() or f.is_symlink() or not f.is_file():
        raise ValueError(f'Invalid source {p}')
    return f

def prepare(database,package,root=None):
    package.mkdir(mode=0o700,parents=True,exist_ok=False)
    db=sqlite3.connect(database.resolve().as_uri()+'?mode=ro',uri=True)
    db.row_factory=sqlite3.Row
    db.execute('PRAGMA query_only=ON')
    db.execute('BEGIN')
    try:
        storage=db.execute('SELECT storage_path FROM music_settings WHERE id=1').fetchone()[0]
        root=root or Path(storage or database.resolve().parents[1]/'music')
        active={r['id']:dict(r) for r in db.execute("SELECT * FROM music_tracks WHERE deleted_at IS NULL AND status='ready' ORDER BY id")}
        if not active: raise ValueError('No active music')
        groups=collections.defaultdict(list)
        for t in active.values(): groups[t['album_id']].append(t)
        media={}
        songs=[]
        albums=[]
        slots=[]
        pairs=[]
        names=set()
        def asset(path,dest,digest,size,name,tags=None):
            if digest in media:return digest
            f=source(root,path)
            if not re.fullmatch('[a-f0-9]{64}',digest) or size<=0 or f.stat().st_size!=size:
                raise ValueError(f'Source does not match catalog: {f.name}')
            key=unicodedata.normalize('NFD',dest).casefold()
            if key in names:raise ValueError(f'Path collision: {dest}')
            names.add(key)
            media[digest]=dict(hash=digest,path=dest,size=size,name=safe(name,175),source=path,tags=tags)
            return digest
        def art(path):
            if not path:return None
            f=source(root,path)
            if f.suffix.lower() not in ('.jpg','.jpeg','.png','.webp'):raise ValueError('Unexpected artwork')
            h=hashlib.sha256(f.read_bytes()).hexdigest()
            return asset(path,'Artwork/'+h+f.suffix.lower(),h,f.stat().st_size,f.name)
        evidence=hashlib.sha256()
        with (package/'evidence').open('xb') as out:
            def save(kind,key,value):
                # Each record is separately recoverable, including incompatible analysis versions.
                data=base64.b64encode(zlib.compress(encode(value),3)).decode()
                line=encode([kind,key,data])+b'\n'
                out.write(line)
                evidence.update(line)
            mappings={}
            for a in db.execute('SELECT * FROM music_albums ORDER BY id'):
                aid=a['id']
                if aid not in groups:continue
                members=groups[aid]
                release=db.execute('SELECT * FROM music_album_releases WHERE album_id=?',(aid,)).fetchone()
                edition=''
                if release:
                    save('release',aid,dict(release))
                    ref=json.loads(release['release_json'])
                    edition=ref['id']
                    links={}
                    for link in json.loads(release['mappings_json']):
                        k,i=link['trackId'],link['index']
                        # A stale mapping stays in the release evidence, never revives a song.
                        if k not in active or active[k]['album_id']!=aid: continue
                        if i in links or k in mappings or not 0<=i<len(ref['tracks']):raise ValueError('Conflicting release links')
                        links[i]=k
                        mappings[k]=ref['tracks'][i]
                    for i,slot in enumerate(ref['tracks']):
                        slots.append(dict(album=aid,disc=slot['disc_number'],position=slot['track_number'],title=slot['title'],recording=slot.get('recording_id') or '',song=links.get(i)))
                cover=art(a['artwork']) or next((art(t['artwork']) for t in members if t['artwork']),None)
                albums.append(dict(id=aid,title=a['title'],artist=a['artist'],year=a['year'],edition=edition,homemade=a['homemade'],cover=cover))
                save('album',aid,dict(a))
                for t in sorted(members,key=lambda v:bool(v['audio_source_id'])):
                    k=t['id']
                    slot=mappings.get(k,{})
                    pos=slot.get('track_number') or index(t['track_number'])
                    disc=slot.get('disc_number') or t['disc_number'] or 1
                    song=t['title'] or Path(t['name']).stem
                    songs.append(dict(id=k,album=aid,hash=t['hash'],title=song,artist=t['artist'] or a['artist'],disc=disc,position=pos,genre=a['genre'],recording=slot.get('recording_id') or ''))
                    save('track',k,t)
                    art(t['artwork'])
                    if t['audio_source_id'] and t['audio_source_id'] in active:
                        parent=active[t['audio_source_id']]
                        if (parent['hash'],parent['original'])!=(t['hash'],t['original']):raise ValueError('Broken audio link')
                        continue
                    h=t['hash']
                    if h in media:continue
                    ext=Path(t['original']).suffix.lower()
                    if not re.fullmatch(r'\.[a-z0-9]{1,10}',ext):raise ValueError('Unsafe extension')
                    path=f"{safe(a['artist'])}/{safe(a['title'])}/{disc}-{pos:02} {safe(song)} [{h[:12]}]{ext}"
                    info=json.loads(t['metadata_json'] or '{}')
                    stream=next((x for x in info.get('streams',[]) if x.get('codec_type')=='audio'),{})
                    fmt=info.get('format',{})
                    lookup=db.execute('SELECT result_json FROM music_identification_cache WHERE hash=?',(h,)).fetchone()
                    tags=dict(codec=t['codec'],duration=t['duration'],bitrate=index(stream.get('bit_rate') or fmt.get('bit_rate')),channels=stream.get('channels'),embedded=any(x.get('disposition',{}).get('attached_pic') for x in info.get('streams',[])),vault=k,acoustid=json.loads(lookup[0]) if lookup else None,original=fmt.get('tags',{}))
                    asset(t['original'],path,h,t['size'],t['name'],tags)
            if len(albums)!=len(groups) or any(t['hash'] not in media for t in songs):raise ValueError('Unresolved album or audio')
            for r in db.execute('SELECT * FROM music_duplicate_pairs ORDER BY id'):
                first,second=r['first_id'],r['second_id']
                if first not in active or second not in active:continue
                save('pair',r['id'],dict(r))
                e=json.loads(r['evidence_json'])
                decision={'pending':'pending','keep-both':'both','not-duplicates':'different','preferred':'prefer'}[r['status']]
                score=e.get('similarity')
                pairs.append(dict(lhs=min(first,second),rhs=max(first,second),evidence='Local audio · Vault '+str(score)+'%' if score!=None and not e.get('manual') else 'Vault review',decision=decision,preferred=r['preferred_id']))
            for r in db.execute('SELECT * FROM music_fingerprints ORDER BY track_id'):
                if r['track_id'] in active:save('fingerprint',r['track_id'],dict(r))
            for r in db.execute('SELECT * FROM music_merged_tags ORDER BY winner_id,source_id'):
                if r['winner_id'] in active:save('merged',r['winner_id']+':'+r['source_id'],dict(r))
            for r in db.execute('SELECT * FROM music_reference_fingerprints ORDER BY recording_id'):
                save('reference',r['recording_id'],dict(r))
            for r in db.execute('SELECT * FROM music_reference_comparisons ORDER BY hash,recording_id'):
                if r['hash'] in media:save('comparison',r['hash']+':'+r['recording_id'],dict(r))
        aliases=[list(r) for r in db.execute('SELECT alias_key,name FROM music_artist_aliases ORDER BY alias_key')]
        manifest=dict(version=1,albums=albums,songs=songs,slots=slots,pairs=pairs,aliases=aliases,files=list(media.values()),evidence=evidence.hexdigest())
        payload=encode(manifest)
        (package/'manifest').write_bytes(payload)
        (package/'root').write_text(str(root.resolve()))
        print(hashlib.sha256(payload).hexdigest(),len(albums),'albums',len(songs),'songs',len(media),'files',len(pairs),'decisions',flush=True)
    finally:db.close()

def copy_checked(src,dest,expected):
    # Only a dedicated staging directory is writable here. Resume verifies
    # completed files and never replaces a published original.
    if dest.is_symlink():raise ValueError('Unexpected link')
    if dest.exists():
        with dest.open('rb') as old:
            if hashlib.file_digest(old,'sha256').hexdigest()!=expected:raise ValueError('Existing stage mismatch')
        return
    with tempfile.NamedTemporaryFile(dir=dest.parent,delete=False) as out:
        tmp=Path(out.name)
        h=hashlib.sha256()
        with src.open('rb') as f:
            while block:=f.read(1024*1024):
                h.update(block)
                out.write(block)
        if h.hexdigest()!=expected:raise ValueError('Source checksum changed: '+src.name)
    if dest.exists():raise ValueError('Staging conflict')
    tmp.rename(dest)

def stage(package,originals):
    payload=(package/'manifest').read_bytes()
    digest=hashlib.sha256(payload).hexdigest()
    root=Path((package/'root').read_text())
    m=json.loads(payload)
    if not originals.is_dir() or originals.is_symlink(): raise ValueError('Missing Originals')
    folder=originals/('.vault-music-'+digest)
    if folder.is_symlink():raise ValueError('Unexpected link')
    folder.mkdir(mode=0o700,exist_ok=True)
    if (folder/'ready').exists():raise ValueError('Stage already submitted')
    if shutil.disk_usage(folder).free<sum(x['size'] for x in m['files'])+2**30:raise ValueError('Not enough space')
    copy_checked(package/'manifest',folder/'manifest',digest)
    copy_checked(package/'evidence',folder/'evidence',m['evidence'])
    done=0
    for i,x in enumerate(m['files'],1):
        if not re.fullmatch('[a-f0-9]{64}',x['hash']):raise ValueError('Invalid hash')
        copy_checked(source(root,x['source']),folder/x['hash'],x['hash'])
        done+=x['size']
        if i%50==0 or i==len(m['files']):print(time.strftime('%T'),i,len(m['files']),done,flush=True)
    (folder/'ready').touch(exist_ok=False)

if __name__=='__main__':
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('package',type=Path)
    group=cli.add_mutually_exclusive_group(required=True)
    group.add_argument('--prepare',type=Path,metavar='VAULT_DB')
    group.add_argument('--stage',type=Path,metavar='HEARTH_ORIGINALS')
    cli.add_argument('--music-root',type=Path)
    a=cli.parse_args()
    if a.prepare:prepare(a.prepare,a.package,a.music_root)
    else:stage(a.package,a.stage)
