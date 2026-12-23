#!/usr/bin/env python3
"""Read-only Vault Music inventory. No Sketos connection or provider requests."""
import argparse
import collections
import datetime
import json
from pathlib import Path
import sqlite3
import stat


def inventory(database):
    db = sqlite3.connect(database.resolve().as_uri() + '?mode=ro', uri=True, timeout=5)
    db.row_factory = sqlite3.Row
    try:
        db.execute('PRAGMA query_only=ON')
        db.execute('BEGIN')
        def rows(q):
            return [dict(r) for r in db.execute(q)]
        # Only select catalog evidence, never provider settings or credentials.
        return dict(
            root=db.execute('SELECT storage_path FROM music_settings WHERE id=1').fetchone()[0],
            tracks=rows('''SELECT t.id,t.hash,t.original,t.size,t.name,t.title,t.artist,t.album_id,
              t.disc_number,t.track_number,t.codec,t.status,t.deleted_at,t.audio_source_id,t.artwork,
              t.catalog_revision,f.chromaprint_status, f.chromaprint_json IS NOT NULL AS fingerprint,
              json_array_length(c.result_json,'$.recordings') AS hits
              FROM music_tracks t LEFT JOIN music_fingerprints f ON f.track_id=t.id
              LEFT JOIN music_identification_cache c ON c.hash=t.hash'''),
            albums=rows('''SELECT a.id,a.title,a.artist,a.year,a.homemade,a.artwork,
              r.release_json,r.mappings_json FROM music_albums a
              LEFT JOIN music_album_releases r ON r.album_id=a.id ORDER BY a.artist COLLATE NOCASE,a.title COLLATE NOCASE'''),
            pairs=rows('''SELECT first_id,second_id,status,preferred_id,
              json_extract(evidence_json,'$.similarity') AS similarity,
              json_extract(evidence_json,'$.method') AS method,
              coalesce(json_extract(evidence_json,'$.manual'),0) AS manual FROM music_duplicate_pairs'''),
            merged=rows('SELECT winner_id,count(*) n FROM music_merged_tags GROUP BY winner_id'),
            receipts=dict(db.execute('SELECT status,count(*) FROM music_items GROUP BY status')))
    finally:
        db.close()


def check(root, name, size=None):
    # Catalog paths are untrusted. Only inspect files directly under the
    # established Vault media folders, without following links.
    path = Path(name)
    folder = 'artwork' if size is None else 'originals'
    if len(path.parts) != 2 or path.parts[0] != folder or path.name == '..':
        return 'unexpected path'
    try:
        info = (root / path).lstat()
    except OSError as e:
        return e.strerror
    if not stat.S_ISREG(info.st_mode):
        return 'not a regular file'
    if not info.st_size:
        return 'empty file'
    if size is not None and size != info.st_size:
        return 'size changed'
    return ''


def preview(database, root=None):
    raw = inventory(database)
    root = root or (Path(raw['root']) if raw['root'] else database.resolve().parents[1] / 'music')
    if not root.is_absolute() or not (root/'originals').is_dir():
        raise ValueError('Supply the mounted Vault Music folder with --music-root')
    for folder in ('originals','artwork'):
        if (root/folder).is_symlink():
            raise ValueError('Unexpected symlink under Music')
    tracks = {t['id']:t for t in raw['tracks']}
    active = {k:t for k,t in tracks.items() if t['status']=='ready' and not t['deleted_at']}
    by_hash = {}
    by_album = collections.defaultdict(list)
    artwork = set()
    issues, pairs, albums = [], [], []
    s = collections.Counter({k:0 for k in ('hits','empty','uncovered','pending','keep-both','groups','releases','complete','stale','errors','trash_bytes','file_errors','art_bytes')})
    def label(t):
        return (t['title'] or t['name']) + ' — ' + (t['artist'] or 'Unknown artist')
    def issue(kind, title, detail):
        issues.append([kind,title,detail])
    for k,t in active.items():
        source=tracks.get(t['audio_source_id'] or k)
        if not source or any(source[f]!=t[f] for f in ('hash','original','size')):
            issue('Source link',label(t),'Shared audio reference needs review')
        by_hash.setdefault(t['hash'],source or t)
        by_album[t['album_id']].append(t)
        if t['artwork']: artwork.add(t['artwork'])
    for t in tracks.values():
        if t['status']!='ready' and not t['deleted_at']:
            issue('Import error',t['name'],check(root,t['original'],t['size']) or 'On disk, Vault could not process it')
            s['errors']+=1
        elif t['deleted_at'] and not t['audio_source_id'] and t['hash'] not in by_hash:
            s['trash_bytes']+=t['size']
    losers, inherited = set(),set()
    graph=collections.defaultdict(set)
    album_names={a['id']:a['title'] for a in raw['albums']}
    def version(k):
        t=active[k]
        return [label(t),album_names.get(t['album_id']),t['codec'],t['size'],t['name']]
    for p in raw['pairs']:
        a,b=p['first_id'],p['second_id']
        if p['status']=='preferred' and p['preferred_id'] in (a,b):
            losers.add(b if p['preferred_id']==a else a)
        if a not in active or b not in active: continue
        s[p['status']]+=1
        if p['status'] in ('pending','preferred') and p['method']=='chromaprint-full-v1' and (p['similarity'] or 0)>=95 and not p['manual']:
            for x,y in [(a,b),(b,a)]:
                if active[x]['hits'] is None and active[y]['hits'] is not None:
                    inherited.add(active[x]['hash'])
        if p['status']=='pending':
            graph[a].add(b)
            graph[b].add(a)
        pairs.append([p['status'],version(a),version(b),p['similarity']])
    seen=set()
    for start in graph:
        if start in seen: continue
        s['groups']+=1
        todo=[start]
        while todo:
            k=todo.pop()
            if k not in seen:
                seen.add(k)
                todo.extend(graph[k]-seen)
    s['pending_tracks']=len(seen)
    s.update(entries=len(active),files=len(by_hash),linked=sum(bool(t['audio_source_id']) for t in active.values()),
             trash=sum(bool(t['deleted_at']) for t in tracks.values()),
             reviewed_out=sum(bool(t['deleted_at']) and k in losers for k,t in tracks.items()),
             revisions=sum(t['catalog_revision']>0 for t in active.values()),
             merged=sum(r['n'] for r in raw['merged'] if r['winner_id'] in active),
             inherited=len(inherited),catalog_albums=len(raw['albums']))
    for t in by_hash.values():
        s['bytes']+=t['size']
        reason=check(root,t['original'],t['size'])
        if reason:
            issue('Audio file',label(t),reason)
            s['file_errors']+=1
        s['fingerprints']+=int(t['chromaprint_status']=='ready' and t['fingerprint'])
        s['no_lookup' if t['hits'] is None else 'hits' if t['hits'] else 'empty']+=1
    for a in raw['albums']:
        members=by_album.pop(a['id'],[])
        if not members: continue
        if a['artwork']: artwork.add(a['artwork'])
        ids={t['id'] for t in members}
        mapping={}
        release=json.loads(a['release_json'] or '{}')
        slots=release.get('tracks',[])
        used=set()
        for link in json.loads(a['mappings_json'] or '[]'):
            k,i=link['trackId'],link['index']
            if k not in ids or not isinstance(i,int) or not 0<=i<len(slots) or i in used or k in mapping:
                reason='In Trash' if tracks.get(k,{}).get('deleted_at') else 'Different album' if k in active and k not in ids else 'Unresolved link'
                issue('Release mapping',a['title'],reason+' · '+(label(tracks[k]) if k in tracks else 'Unknown track'))
                s['stale']+=1
                continue
            mapping[k]=slots[i].get('recording_id')
            used.add(i)
        s['releases']+=bool(release)
        s['slots']+=len(slots)
        s['mapped']+=len(used)
        s['recordings']+=sum(bool(r) for r in mapping.values())
        s['complete']+=bool(slots) and len(slots)==len(used)
        s['homemade']+=bool(a['homemade'])
        s['art_albums']+=bool(a['artwork'] or any(t['artwork'] for t in members))
        s['repeat_positions']+=len(members)-len({t['hash'] for t in members})
        def number(t):
            n=(t['track_number'] or '').split('/')[0]
            return int(n) if n.isdecimal() else 0
        detail=[]
        for t in sorted(members,key=lambda t:(t['disc_number'],number(t),t['title'] or '')):
            evidence='Inherited' if t['hash'] in inherited else 'Unchecked' if t['hits'] is None else 'Candidates' if t['hits'] else 'No match'
            detail.append([t['disc_number'],number(t),t['title'] or t['name'],t['artist'],t['codec'],evidence,mapping.get(t['id']),bool(t['audio_source_id'])])
        albums.append(dict(title=a['title'],artist=a['artist'],year=a['year'],release=release.get('id'),slots=len(slots),mapped=len(used),homemade=a['homemade'],tracks=detail))
    for members in by_album.values():
        for t in members: issue('Missing album',label(t),'No matching catalog album')
    for path in sorted(artwork):
        reason=check(root,path)
        if reason: issue('Artwork',path,reason)
        else: s['art_bytes']+=(root/path).stat().st_size
    s['art_files']=len(artwork)
    s['albums']=len(albums)
    s['uncovered']=s['no_lookup']-len(inherited)
    return dict(asof=datetime.datetime.now().astimezone().isoformat(timespec='seconds'),summary=dict(s),
                codecs=dict(collections.Counter(t['codec'] for t in by_hash.values())),
                albums=albums,issues=issues,pairs=pairs,receipts=raw['receipts'])


if __name__=='__main__':
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('database',type=Path)
    cli.add_argument('--music-root',type=Path)
    cli.add_argument('--html',action='store_true',help='Render the standalone interactive report')
    args=cli.parse_args()
    data=json.dumps(preview(args.database,args.music_root),ensure_ascii=False)
    if args.html:
        template=Path(__file__).with_suffix('.html').read_text()
        data=template.replace('/*CATALOG*/',data.replace('<',r'\u003c'))
    print(data)
