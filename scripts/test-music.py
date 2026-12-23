"""Only generated audio, a temporary Core and an ephemeral loopback port."""
import importlib.util
import io
import json
import uuid
import subprocess
import sqlite3
import wave
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("fixtures", Path(__file__).with_name("test-large-files.py"))
fixtures = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixtures)


def audio(seed):
    buf = io.BytesIO()
    with wave.open(buf, "wb") as f:
        f.setparams((1, 1, 8000, 0, "NONE", ""))
        f.writeframes(bytes([seed, 127]) * 8000)
    return buf.getvalue()


class Music(fixtures.LargeFiles):
    test_upload_resume_existing_sparse_file_and_permissions = None

    def launch(self, token=None):
        return self.api("launch", {"app": "music"}, token=token)["token"]

    def call(self, action, status=200, token=None, **body):
        data = dict(action=action, **body)
        if action not in ("browse", "ticket"):
            data.setdefault("operation", str(uuid.uuid4()))
            data.setdefault("version", self.version)
        _, result = self.request("POST", "/music-api", json.dumps(data),
                                 {"Content-Type": "application/json"}, status, token or self.key)
        if status == 200:
            result = json.loads(result)
            if "version" in result:
                self.version = result["version"]
            return result

    def items(self, section, **kw):
        return self.call("browse", section=section, **kw)["items"]

    def test_retired_music_actions(self):
        self.api("set-app", {"app": "music", "enabled": True})
        self.key=self.launch();self.version=0
        for action in ("scan", "release", "trashAlbum"):
            self.call(action, personal=True, status=400, id="fixture", audio="fixture", slots=[])

    def test_album_merge_and_track_move(self):
        self.api("set-app", {"app":"music","enabled":True})
        self.key=self.launch();self.version=0
        folder=self.base/"merge-music";folder.mkdir()
        root=self.files("approve-root",dict(label="Merge fixtures",path=str(folder)))
        def add(name,album,position,seed):
            path=folder/(name+".wav");path.write_bytes(audio(seed))
            file=self.finish(self.files("register",dict(begin=dict(operation=str(uuid.uuid4()),name=path.name,root=root["id"],path=path.name))))[0]["file"]
            return self.call("import",personal=True,file=file,revision=1,title=name,album=album,artist="Fixture",track=str(position))["song"]
        source_song=add("Shared","Source",3,10)
        extra=add("Extra","Source",2,11)
        target_song=add("First","Destination",1,12)
        source,destination=[next(a["id"] for a in self.items("albums",personal=True) if a["title"]==name) for name in ("Source","Destination")]
        self.call("place",personal=True,id=source_song,album=destination)
        copied=next(t["id"] for t in self.items("songs",personal=True) if t["album"]==destination and t["title"]=="Shared")
        self.call("tag-track",personal=True,id=extra,tags=["Family"])
        self.call("tag-album",personal=True,id=source,tags=["Genre/Choral"])
        self.call("tag-album",personal=True,id=source,tags=[])
        self.assertEqual(json.loads(next(t for t in self.items("songs",personal=True) if t["id"]==extra)["track_tags"]),["Family"])
        self.call("tag-album",personal=True,id=source,tags=["Genre/Choral"])
        self.call("tag-track",personal=True,id=copied,tags=["Destination"])
        selected=self.items("tag-songs",personal=True,id=json.dumps(["genre","genre/choral","family"]))
        self.assertEqual({t["id"] for t in selected},{extra,source_song});self.assertEqual(len(selected),2)
        self.call("playlist",personal=True,title="Review",songs=[source_song,extra])
        self.call("pair",personal=True,id=source_song,other=target_song)
        self.call("discogs-release",personal=True,id=destination,release=1234,title="Destination",artist="Fixture",date="2001",slots=[dict(title="First",disc=1,position=1),dict(title="Extra",disc=1,position=2),dict(title="Shared",disc=1,position=3)])
        target_before=next(a for a in self.items("albums",personal=True) if a["id"]==destination)
        moved=self.call("move",personal=True,id=extra,title="Source - Other Songs",artist="Fixture",new=True)
        self.assertNotEqual(moved["album"],source)
        self.call("undo",personal=True,seq=moved["version"])
        self.call("merge-albums",personal=True,id=source,album=source,status=400)
        result=self.call("merge-albums",personal=True,id=source,album=destination)
        self.assertEqual(result["replacedSongs"],{source_song:copied})
        albums=self.items("albums",personal=True)
        self.assertEqual(len(albums),1)
        for field in ("id","title","artist","year","edition","cover","discogs_release"):
            self.assertEqual(albums[0][field],target_before[field])
        self.assertEqual({t["id"] for t in self.items("songs",personal=True)},{copied,extra,target_song})
        merged_tags=json.loads(next(t for t in self.items("songs",personal=True) if t["id"]==copied)["track_tags"])
        self.assertEqual(set(merged_tags),{"Destination","Genre/Choral"})
        self.assertEqual([p["song"] for p in self.items("entries",personal=True)],[copied,extra])
        self.assertEqual(next(s["song"] for s in self.items("slots",personal=True) if s["title"]=="Extra"),extra)
        self.assertEqual({self.items("pairs",personal=True)[0][k] for k in ("lhs","rhs")},{copied,target_song})
        self.call("undo",personal=True,seq=result["version"])
        self.assertEqual(len(self.items("albums",personal=True)),2)
        self.assertEqual([p["song"] for p in self.items("entries",personal=True)],[source_song,extra])
        self.assertEqual(len(self.items("songs",personal=True)),4)

    def test_personal_originals_stay_outside_family(self):
        self.api("set-app", {"app":"music","enabled":True})
        self.key = self.launch()
        self.version = 0
        base = self.core/"Data"/"Shared"/"Family"
        for personal, seed in [(True, 4), (False, 7)]:
            data = audio(seed)
            job = self.call("upload", personal=personal, begin=dict(name="Fixture.wav", size=len(data),
                                                                     operation=str(uuid.uuid4())))
            self.request("PATCH", "/file-api/uploads/"+job["id"], data,
                         {"Content-Type": "application/offset+octet-stream", "Upload-Offset": "0"}, 204)
            self.assertFalse(any(f.is_file() for f in base.rglob("*")))
            file = self.finish(job)[0]["file"]
            self.call("import", personal=personal, file=file, revision=1)
            original = self.core/"Data"/self.files("info", {"file":file})["versions"][0]["path"]
            self.assertEqual(original.read_bytes(), data)
            self.assertEqual(base in original.parents, not personal)
            if personal:
                self.call("ticket", file=file, revision=1, status=404)
        shared = [f for f in base.rglob("*") if f.is_file()]
        self.assertEqual(shared, [original])
        self.assertIn(base/"Music", original.parents)
        self.assertNotEqual(self.items("songs")[0]["digest"], self.items("songs", personal=True)[0]["digest"])

    def test_music(self):
        self.api("set-app", {"app": "music", "enabled": True})
        # Model an existing household that already had a Family Space.
        self.stop()
        state = self.core / "state.json"
        config = json.loads(state.read_text())
        self.assertIn("owner", config["spaces"]["Family"])
        config["family_sharing"]=False
        state.write_text(json.dumps(config))
        self.start()
        self.token = self.api("login", {"user":"owner","password":"large file test password"})["token"]
        self.assertFalse(self.api("status")["family"])
        self.key = self.launch()
        self.version = 0
        self.call("browse", section="songs", status=401)
        self.assertEqual(self.items("songs", personal=True), [])
        self.api("set-sharing",{"enabled":True})
        self.assertTrue(self.api("status")["family"])
        self.key = self.launch()
        self.assertEqual(self.items("songs"), [])
        self.call("browse", section="songs", token=self.api("launch", {"app": "files"})["token"], status=401)
        data = audio(3)
        job = self.call("upload", begin=dict(name="One.wav", size=len(data), operation=str(uuid.uuid4())))
        self.request("PATCH", "/file-api/uploads/"+job["id"], data,
                     {"Content-Type": "application/offset+octet-stream", "Upload-Offset": "0"}, 204)
        file = self.finish(job)[0]["file"]
        self.assertTrue(self.files("info", {"file": file})["versions"][0]["path"].startswith("Shared/Family/Music/"))
        info = dict(title="Same", artist="Singer", album="LP", track="2", disc="1", revision=1)
        first = dict(info, file=file, operation="repeat-this-request", version=0)
        result = self.call("import", **first)
        self.assertEqual(result["result"], "added")
        self.assertEqual(result, self.call("import", **first))
        song = result["song"]
        folder = self.base / "fixture"
        folder.mkdir()
        path = folder/"Two.wav"
        path.write_bytes(audio(4))
        before = path.stat()
        root = self.files("approve-root", dict(label="Fixture", path=str(folder)))
        register = dict(operation=str(uuid.uuid4()), name=path.name, root=root["id"], path=path.name)
        second = self.finish(self.files("register", dict(begin=register)))[0]["file"]
        other = self.call("import", file=second, genre="Jazz", **info)["song"]
        self.assertEqual((before.st_ino, before.st_mtime_ns), (path.stat().st_ino, path.stat().st_mtime_ns))
        pair = self.items("pairs")[0]
        self.call("decide", id=pair["id"], decision="both")
        self.assertEqual(self.items("pairs")[0]["decision"], "both")
        self.call("undo", seq=self.version)
        self.call("decide", id=pair["id"], decision="different")
        self.call("undo", seq=self.version)
        decision = self.call("decide", id=pair["id"], decision="prefer", keep=song, inherit=["genre"])
        self.assertEqual(self.items("credits", id=song)[0]["value"], "Jazz")
        self.assertEqual(self.call("import", file=second, **info)["result"], "duplicate")
        self.assertEqual(sum(t["trashed"] for t in self.items("songs")), 1)
        self.assertEqual(len(self.items("imports")), 3)
        self.call("undo", seq=decision["version"])
        self.assertEqual(self.items("credits", id=song), [])
        self.assertEqual(sum(t["trashed"] for t in self.items("songs")), 0)
        album = self.items("albums")[0]["id"]
        slots = [dict(title="Missing", disc=1, position=1), dict(title="Same", disc=1, position=2, song=song)]
        with sqlite3.connect(self.core/"Meta"/"hearth.sqlite") as db:
            db.execute("UPDATE music_albums SET edition='Edition 1' WHERE id=?",[album])
            for slot in slots: db.execute("INSERT INTO music_slots VALUES(?,?,?,?,?,?,?,?)",[str(uuid.uuid4()),"@Family",album,slot["disc"],slot["position"],slot["title"],"",slot.get("song")])
        self.assertIsNone(self.items("slots")[0]["song"])
        # Discogs settings are write-only and remain usable after restart.
        self.assertFalse(self.call("discogs-settings")["configured"])
        self.call("discogs-search",album=album,title="LP",status=409)
        def configure_discogs(value,key=None,status=200):
            credentials=value if isinstance(value,dict) else {"token":value}
            _,body=self.request("POST","/music-api",json.dumps({"action":"discogs-configure","personal":True,**credentials}),{"Content-Type":"application/json"},status,key or self.key)
            return json.loads(body) if status==200 else None
        self.assertEqual(configure_discogs("fixture-token-1234"),{"configured":True,"mode":"token"})
        self.assertEqual(self.call("discogs-settings"),{"configured":True,"mode":"token"})
        self.api("add-user",{"user":"discogs-reader","password":"reader music fixture password"})
        reader=self.api("login",{"user":"discogs-reader","password":"reader music fixture password"})["token"]
        # Use personal settings access to check admin-only mutation without network calls.
        configure_discogs("other-token-1234",key=self.launch(reader),status=403)
        self.stop();self.start();self.key=self.launch()
        self.assertEqual(self.call("discogs-settings"),{"configured":True,"mode":"token"})
        self.assertEqual(configure_discogs({"mode":"app","consumerKey":"fixture-app-key","consumerSecret":"fixture-app-secret"}),{"configured":True,"mode":"app"})
        self.assertEqual(self.call("discogs-settings"),{"configured":True,"mode":"app"})
        self.stop();self.start();self.key=self.launch()
        self.assertEqual(self.call("discogs-settings"),{"configured":True,"mode":"app"})
        # Two local recordings at one identical title/position are ambiguous.
        receipt=self.call("discogs-release",id=album,release=249504,slots=slots)
        self.assertEqual(self.items("albums")[0]["discogs_release"],249504)
        self.assertEqual(self.items("albums")[0]["edition"],"Edition 1")
        self.assertTrue(all(s["song"] is None for s in self.items("slots")))
        self.assertEqual(len(self.items("songs")),2)
        # An album selected by an earlier version can load credits and album details without resetting its slots.
        previous_slots=self.items("slots")
        refresh=self.call("discogs-credits",id=album,release=249504,title="Refreshed LP",artist="Release artist",date="1998",slots=[dict(s,artist="Release artist") for s in slots])
        self.assertEqual([s["id"] for s in self.items("slots")],[s["id"] for s in previous_slots])
        self.assertTrue(all(s["artist"]=="Release artist" and s["song"] is None for s in self.items("slots")))
        self.assertEqual(self.items("albums")[0]["title"],"Refreshed LP")
        self.call("undo",seq=refresh["version"])
        self.call("undo",seq=receipt["version"])
        self.assertIsNone(self.items("albums")[0]["discogs_release"])
        self.assertEqual(self.items("slots")[1]["song"],song)
        edit_receipt=self.call("edit",id=other,title="Extra",artist="Singer",disc=1,position=3,genre="Jazz",recording="")
        official_slots=[dict(slots[0],artist="Guest Singer"),dict(slots[1],artist="Official Singer")]
        receipt=self.call("discogs-release",id=album,release=249504,slots=official_slots,title="Official LP",artist="Official Album Artist",date="1999-02-03")
        album_info=self.items("albums")[0]
        self.assertEqual((album_info["title"],album_info["artist"],album_info["year"],album_info["edition"],album_info["discogs_release"]),("Official LP","Official Album Artist","1999-02-03","Edition 1",249504))
        expected=self.items("slots")
        self.assertEqual(expected[1]["song"],song)
        self.assertEqual(expected[1]["artist"],"Official Singer")
        self.assertIsNone(expected[0]["song"])
        self.assertEqual(expected[0]["artist"],"Guest Singer")
        self.assertEqual(len(self.items("songs")),2)
        match=self.call("fill",slot=expected[0]["id"],id=other)
        track=next(s for s in self.items("songs") if s["id"]==other)
        self.assertEqual((track["title"],track["artist"],track["disc"],track["position"]),("Missing","Guest Singer",1,1))
        self.assertEqual(self.items("slots")[0]["song"],other)
        self.call("undo",seq=match["version"])
        self.assertIsNone(self.items("slots")[0]["song"])
        self.call("undo",seq=receipt["version"])
        self.call("undo",seq=edit_receipt["version"])
        configure_discogs("")
        self.assertFalse(self.call("discogs-settings")["configured"])
        self.call("place", id=song, title="Second LP", artist="Singer")
        self.assertEqual(len(self.items("songs")), 3)
        shared = next(t for t in self.items("songs") if t["album"] != album)
        self.call("discogs-release", id=shared["album"], release=123, slots=[dict(title="Track", disc=2, position=4)])
        slot = next(s for s in self.items("slots") if s["album"] == shared["album"])
        self.call("fill", slot=slot["id"], id=other)
        self.assertEqual(len(self.items("songs")), 4)
        self.call("undo", seq=self.version)
        self.assertEqual(len(self.items("songs")), 3)
        self.call("batch", changes=[dict(action="trash",id=t["id"]) for t in self.items("songs") if t["album"]==album])
        self.assertEqual(sum(t["trashed"] for t in self.items("songs")), 2)
        self.call("undo", seq=self.version)
        self.call("playlist", title="Repeat", songs=[other, song, other])
        self.assertEqual([e["song"] for e in self.items("entries")], [other, song, other])
        self.call("merge", **{"from": "Singer", "artist": "Artist"})
        self.call("undo", seq=self.version-1, status=409)
        self.assertEqual(self.items("aliases")[0]["artist"], "Artist")
        self.call("batch", changes=[dict(action="trash", id=song), dict(action="trash", id="invalid")], status=400)
        self.assertFalse(any(t["trashed"] for t in self.items("songs")))
        self.assertTrue(self.items("changes", id=str(self.version)))
        self.call("trash", id=song, version=1, status=409)
        self.assertFalse(self.items("songs", personal=True))
        self.api("add-user", {"user": "reader", "password": "reader file test password"})
        reader = self.api("login", {"user": "reader", "password": "reader file test password"})["token"]
        self.assertTrue(self.api("status", token=reader)["family"])
        self.api("set-sharing",{"enabled":False})
        self.call("browse", section="songs", token=self.launch(reader), status=401)
        self.api("set-sharing",{"enabled":True})
        key = self.launch(reader)
        self.assertEqual(len(self.items("songs", token=key)), 3)
        self.request("GET", "/file-api/content/"+file, token=reader, status=404)
        headers, ticket = self.request("POST", "/music-api", json.dumps(dict(action="ticket", file=file, revision=1)),
                                       {"Content-Type": "application/json"}, token=key)
        url = json.loads(ticket)["url"]
        h = {"Cookie": headers["set-cookie"].split(";")[0], "Range": "bytes=1-21"}
        self.assertEqual(self.request("GET", url, headers=h, token="", status=206)[1], data[1:22])
        # Repeated playback requests must not consume a global download budget.
        for _ in range(260):
            repeated, _ = self.request("POST", "/music-api", json.dumps(dict(action="ticket", file=file, revision=1)), {"Content-Type":"application/json"}, token=key)
            self.assertEqual(repeated["set-cookie"].split(";")[0],h["Cookie"])
        self.assertEqual(self.request("GET", url+"?revision=1&inline=true",headers={"Range":"bytes=1-21"},token=key,status=206)[1],data[1:22])
        pending = self.call("upload", token=key, begin=dict(name="Revoked.wav", size=1, operation=str(uuid.uuid4())))
        self.api("set-sharing",{"enabled":False})
        self.request("PATCH", "/file-api/uploads/"+pending["id"], b"x",
                     {"Content-Type": "application/offset+octet-stream", "Upload-Offset": "0"}, 403, reader)
        self.request("DELETE", "/file-api/uploads/"+pending["id"], token=reader, status=204)
        self.request("GET", url, headers=h, token="", status=401)
        self.api("set-sharing",{"enabled":True})
        self.stop()
        self.start()
        self.token = self.api("login", {"user": "owner", "password": "large file test password"})["token"]
        self.key = self.launch()
        self.assertEqual(len(self.items("songs")), 3)
        self.assertEqual(self.items("pairs")[0]["decision"], "pending")
        path = folder/"Missing.wav"
        path.write_bytes(audio(8))
        begin = dict(operation=str(uuid.uuid4()), name=path.name, root=root["id"], path=path.name)
        third = self.finish(self.files("register", dict(begin=begin)))[0]["file"]
        added = self.call("import", file=third, revision=1, title="Missing", album="LP", artist="Artist", track="1")
        self.assertEqual(next(s for s in self.items("slots") if s["title"]=="Missing")["song"], added["song"])


if __name__ == "__main__":
    unittest.main()
