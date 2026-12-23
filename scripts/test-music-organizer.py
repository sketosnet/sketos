"""Organize synthetic Music originals and embed the catalog's chosen artwork."""
import hashlib
import importlib.util
import json
from pathlib import Path
import sqlite3
import subprocess
import time
import unittest
import uuid

spec=importlib.util.spec_from_file_location("music",Path(__file__).with_name("test-music.py"))
music=importlib.util.module_from_spec(spec);spec.loader.exec_module(music)

def ffmpeg(*args):
    return subprocess.check_output(["ffmpeg","-nostdin","-v","error",*map(str,args)])

def audio_hash(path):
    return ffmpeg("-i",path,"-map","0:a","-c:a","copy","-f","hash","-hash","sha256","-")

def tags(path):
    return json.loads(subprocess.check_output(["ffprobe","-v","error","-show_format","-show_streams","-of","json",str(path)]))

class Organizer(music.Music):
    # Run only this dedicated test when discovered directly.
    test_music=None
    test_retired_music_actions=None
    test_album_merge_and_track_move=None
    test_personal_originals_stay_outside_family=None

    def upload(self,path):
        body=path.read_bytes()
        job=self.call("upload",begin={"operation":str(uuid.uuid4()),"name":path.name,"size":len(body)})
        self.request("PATCH","/file-api/uploads/"+job["id"],body,{"Content-Type":"application/offset+octet-stream","Upload-Offset":"0"},204)
        return self.finish(job)[0]["file"]

    def wait_for_job(self,id):
        deadline=time.monotonic()+60
        while time.monotonic()<deadline:
            job=self.call("organizer-settings")["job"]
            if job and job["id"]==id and job["state"] not in ("queued","running"):
                return job,self.call("organizer-settings")["issues"]
            time.sleep(.15)
        self.fail("Music organizer did not finish")

    def test_organizer(self):
        self.api("set-app",{"app":"music","enabled":True})
        self.key=self.launch();self.version=0
        source=self.base/"source";source.mkdir()
        originals=[]
        for i,ext in enumerate(("mp3","m4a","flac"),1):
            path=source/f"Track {i}.{ext}"
            ffmpeg("-f","lavfi","-i",f"sine=frequency={440+i*50}:duration=1",
                   "-metadata","artist=Old artist","-metadata","album=Old album",
                   "-metadata",f"title=Old track {i}","-metadata","comment=Preserve this comment",path)
            file=self.upload(path)
            self.call("import",file=file,revision=1,album="Old album",album_artist="Old artist",artist="Old artist",title=f"Track {i}",track=str(i))
            version=self.files("info",{"file":file})["versions"][0]
            originals.append((path,file,self.core/"Data"/version["path"],audio_hash(path)))
        small=self.call("browse",section="songs",limit=2,offset=0)
        self.assertEqual((small["limit"],len(small["items"])),(2,2))
        self.assertEqual(len(self.call("browse",section="songs",limit=2,offset=2)["items"]),1)
        album=self.items("albums")[0]
        release_id="0a123456-1234-4321-9876-123456789abc"
        self.call("album",id=album["id"],title="New Album",artist="New Album Artist",year="2024",edition=release_id)
        self.assertEqual(self.items("albums")[0]["edition"],release_id)
        for i,song in enumerate(self.items("songs"),1):
            self.call("edit",id=song["id"],title=f"New Track {i}",artist="New Artist",position=i,disc=2 if i==3 else 1,genre="Gospel",recording="")
        cover=self.base/"Cover.jpg"
        cover.write_bytes((Path(__file__).resolve().parents[1]/"tests/fixtures/photos-live.jpg").read_bytes())
        cover_id=self.upload(cover)
        self.call("cover",id=album["id"],file=cover_id,revision=1)
        self.assertEqual(self.request("GET","/file-api/content/music_"+cover_id+"?revision=1&inline=true",token=self.key)[1],cover.read_bytes())
        self.call("organizer-configure",organize=True,tags=True,daily=False)
        job=self.call("organizer-start")["job"]
        # Restart while the queued job is durable. The owner does not need to sign in again.
        self.process.kill();self.process.wait(timeout=10);self.process.stdout.close();self.process=None
        self.start();self.key=self.launch()
        done,issues=self.wait_for_job(job["id"])
        self.assertEqual((done["state"],done["done"],done["moved"],done["tagged"]),("complete",3,3,3),(done,issues))
        for i,(source,file,old,expected_hash) in enumerate(originals,1):
            actual=self.core/"Data"/"Music"/"New Album Artist"/"New Album"/f"{i:02} New Track {i}.{source.suffix[1:]}"
            self.assertFalse(old.exists())
            self.assertTrue(actual.is_file(),actual)
            self.assertEqual(audio_hash(actual),expected_hash)
            raw=tags(actual);fields={k.lower():v for k,v in raw["format"]["tags"].items()}
            self.assertEqual(fields["title"],f"New Track {i}")
            self.assertEqual(fields["artist"],"New Artist")
            self.assertEqual(fields["album"],"New Album")
            disc_number,_,total=fields.get("disc",fields.get("discnumber","")).partition("/")
            self.assertEqual(disc_number,"2" if i==3 else "1",fields)
            self.assertEqual(total or fields.get("disctotal") or fields.get("totaldiscs"),"2",fields)
            self.assertEqual(fields.get("album_artist",fields.get("albumartist")),"New Album Artist")
            self.assertIn("Preserve this comment",fields.values())
            self.assertTrue(any(s.get("disposition",{}).get("attached_pic") for s in raw["streams"]))
            info=self.files("info",{"file":file})["versions"][0]
            self.assertEqual(info["path"],actual.relative_to(self.core/"Data").as_posix())
            self.assertEqual(info["sha256"],hashlib.sha256(actual.read_bytes()).hexdigest())
            self.assertIn(release_id,json.dumps(tags(actual)))
        self.assertTrue(all(s["embedded"] for s in self.items("songs")))
        # The next pass leaves already synchronized audio alone.
        again=self.call("organizer-start")["job"];done,issues=self.wait_for_job(again["id"])
        self.assertEqual((done["moved"],done["tagged"],done["failed"]),(0,0,0),(done,issues))
        self.assertFalse(list((self.core/"Data"/".hearth-music-maintenance").iterdir()))
        # Correcting an album's disc count updates every original on the next pass.
        song=next(s for s in self.items("songs") if s["disc"]==2)
        self.call("edit",id=song["id"],title=song["title"],artist=song["artist"],position=song["position"],disc=1,genre=song["genre"],recording=song["recording"])
        again=self.call("organizer-start")["job"];done,issues=self.wait_for_job(again["id"])
        self.assertEqual((done["moved"],done["tagged"],done["failed"]),(0,3,0),(done,issues))
        for i,(source,_,_,expected_hash) in enumerate(originals,1):
            actual=self.core/"Data"/"Music"/"New Album Artist"/"New Album"/f"{i:02} New Track {i}.{source.suffix[1:]}"
            fields={k.lower():v for k,v in tags(actual)["format"]["tags"].items()}
            disc_number,_,total=fields.get("disc",fields.get("discnumber","")).partition("/")
            self.assertEqual(disc_number,"1",fields)
            self.assertEqual(total or fields.get("disctotal") or fields.get("totaldiscs"),"1",fields)
            self.assertEqual(audio_hash(actual),expected_hash)
        # An album consolidation must not write other albums, even with the
        # automatic maintenance options disabled.
        unrelated=self.base/"Separate.mp3"
        ffmpeg("-f","lavfi","-i","sine=frequency=1000:duration=1","-metadata","title=Unrelated",unrelated)
        unrelated_id=self.upload(unrelated)
        self.call("import",file=unrelated_id,revision=1,album="Separate",artist="Other",title="Catalog title",track="1")
        unrelated_path=self.core/"Data"/self.files("info",{"file":unrelated_id})["versions"][0]["path"]
        unrelated_bytes=unrelated_path.read_bytes()
        one=next(t for t in self.items("songs") if t["album"]==album["id"])
        self.call("edit",id=one["id"],title=one["title"],artist="Consolidated artist",position=one["position"],disc=one["disc"],genre=one["genre"],recording=one["recording"])
        self.call("organizer-configure",organize=False,tags=False,daily=False)
        scoped=self.call("organizer-album",album=album["id"])["job"]
        done,issues=self.wait_for_job(scoped["id"])
        self.assertEqual((done["state"],done["total"],done["done"],done["tagged"]),("complete",3,3,1),(done,issues))
        updated=self.core/"Data"/self.files("info",{"file":one["file"]})["versions"][0]["path"]
        self.assertEqual({k.lower():v for k,v in tags(updated)["format"]["tags"].items()}["artist"],"Consolidated artist")
        self.assertEqual(unrelated_path.read_bytes(),unrelated_bytes)
        scheduled_settings=self.call("organizer-configure",organize=True,tags=True,daily=True)["settings"]
        self.assertAlmostEqual(scheduled_settings["nextRun"], int(time.time()*1000)+86_400_000,delta=2000)
        self.stop()
        with sqlite3.connect(self.core/"Meta"/"hearth.sqlite") as db:
            db.execute("UPDATE music_organizer_settings SET next_run=0")
        self.start();self.key=self.launch()
        deadline=time.monotonic()+30
        while time.monotonic()<deadline:
            scheduled=self.call("organizer-settings")["job"]
            if scheduled["id"]!=again["id"]:break
            time.sleep(.15)
        self.assertNotEqual(scheduled["id"],again["id"])
        done,issues=self.wait_for_job(scheduled["id"])
        self.assertEqual(done["state"],"complete",(done,issues))
        # A family member can play and browse, but cannot write originals.
        self.api("add-user",{"user":"reader","password":"music organizer reader password"})
        reader=self.api("login",{"user":"reader","password":"music organizer reader password"})["token"]
        self.call("organizer-start",token=self.launch(reader),status=403)

if __name__=="__main__":
    unittest.main()
