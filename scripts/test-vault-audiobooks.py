"""Audiobook migration, permissions, streaming and per-member progress."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import time
import unittest
from unittest.mock import patch


def load(name):
    spec=importlib.util.spec_from_file_location(name,Path(__file__).with_name(name+".py"))
    module=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


music=load("test-music")
transfer=load("vault-audiobooks")


class Audiobooks(music.fixtures.LargeFiles):
    test_upload_resume_existing_sparse_file_and_permissions=None

    def request_book(self,token,action,**values):
        return json.loads(self.request("POST","/audiobooks-api",json.dumps(dict(action=action,**values)),{"Content-Type":"application/json"},token=token)[1])

    def test_import(self):
        self.stop()
        package=self.base/"package"
        package.mkdir()
        source=self.base/"source"
        (source/"originals").mkdir(parents=True)
        audio=[music.audio(1),music.audio(2),music.audio(3)]
        files=[]
        parts=[]
        for i,payload in enumerate(audio,1):
            name=f"{i}.wav"
            (source/"originals"/name).write_bytes(payload)
            digest=hashlib.sha256(payload).hexdigest()
            version,position=(1,i) if i<3 else (2,1)
            filename=f"{position:02} Part.wav"
            files.append(dict(hash=digest,source="originals/"+name,path=f"Author/Book/Version {version}/{filename}",name=filename,size=len(payload)))
            part=dict(id=f"part-{i}",recording=f"recording-{version}",title="Part",position=position,hash=digest,duration=1,chapters=[])
            if i==2:part["narrators"]=["Guest Reader"]
            parts.append(part)
        cover_bytes=(Path(__file__).resolve().parents[1]/"tests"/"fixtures"/"photos-live.jpg").read_bytes()
        (source/"artwork").mkdir()
        (source/"artwork"/"cover.jpg").write_bytes(cover_bytes)
        cover_hash=hashlib.sha256(cover_bytes).hexdigest()
        files.append(dict(hash=cover_hash,source="artwork/cover.jpg",path="Author/Book/Version 1/Cover.jpg",name="Cover.jpg",size=len(cover_bytes)))
        manifest=dict(version=1,books=[dict(id="book-1",author="Author",title="Book",series="Series")],recordings=[dict(id=f"recording-{i}",book="book-1",version=f"Version {i}",year="2024",narrators=["John Doe","Gary McGee"] if i==1 else ["Someone Else"],cover=cover_hash) for i in (1,2)],parts=parts,files=files)
        raw=json.dumps(manifest).encode()
        sha=hashlib.sha256(raw).hexdigest()
        (package/"manifest").write_bytes(raw)
        root=self.core/"Data"
        root.mkdir(mode=0o700,exist_ok=True)
        # Run against the disposable fixture without the production reserve.
        with patch.object(transfer.shutil,"disk_usage",return_value=(0,0,100*1024**3)) as mock:
            mock.return_value=type("Disk",(),{"free":100*1024**3})()
            transfer.stage(package,root,source)
        stage=root/(".vault-audiobooks-"+sha)
        with patch.dict(os.environ,HEARTH_VAULT_AUDIOBOOKS_SHA256=sha):
            self.start()
            for _ in range(200):
                if (stage/"complete").exists():break
                time.sleep(.05)
            self.assertTrue((stage/"complete").exists())
            self.token=self.api("login",{"user":"owner","password":"large file test password"})["token"]
            key=self.api("launch",{"app":"audiobooks"})["token"]
            data=self.request_book(key,"browse")
            self.assertEqual(len(data["books"]),1)
            self.assertEqual(len(data["recordings"]),2)
            self.assertEqual(json.loads(data["recordings"][0]["narrators"]),["John Doe","Gary McGee","Guest Reader"])
            self.assertEqual(json.loads(data["parts"][0]["narrators"]),["John Doe","Gary McGee"])
            self.assertEqual(json.loads(data["parts"][1]["narrators"]),["Guest Reader"])
            self.request_book(key,"progress",recording="recording-1",part="part-1",position=.5,speed=1.5)
            self.assertEqual(self.request_book(key,"browse")["progress"][0]["position"],.5)
            self.api("add-user",{"user":"reader","password":"audiobook reader password"})
            reader=self.api("login",{"user":"reader","password":"audiobook reader password"})["token"]
            reader_key=self.api("launch",{"app":"audiobooks"},token=reader)["token"]
            self.assertEqual(self.request_book(reader_key,"browse")["progress"],[])
            file=data["parts"][0]["file"]
            header,body=self.request("POST","/audiobooks-api",json.dumps({"action":"ticket","file":file}),{"Content-Type":"application/json"},token=reader_key)
            cookie=header["set-cookie"].split(";")[0]
            self.assertEqual(self.request("GET",json.loads(body)["url"]+"?inline=true",headers={"Cookie":cookie,"Range":"bytes=0-15"},token="",status=206)[1],audio[0][:16])
            self.request("POST","/audiobooks-api",json.dumps({"action":"edit","recording":"recording-1","year":"2024","narrators":["Other"]}),{"Content-Type":"application/json"},status=403,token=reader_key)
            self.request("POST","/audiobooks-api",json.dumps({"action":"edit-part","part":"part-1","narrators":["Other"]}),{"Content-Type":"application/json"},status=403,token=reader_key)
            self.request_book(key,"edit",recording="recording-1",year="2024")
            self.request_book(key,"edit-part",part="part-2",narrators=["Different Reader"])
            data=self.request_book(key,"browse")
            self.assertEqual(json.loads(data["recordings"][0]["narrators"]),["John Doe","Gary McGee","Different Reader"])
            self.assertEqual(json.loads(data["parts"][1]["narrators"]),["Different Reader"])
            if os.environ.get("HEARTH_TEST_BROWSER"):
                from playwright.sync_api import sync_playwright,expect
                with sync_playwright() as pw:
                    browser=pw.chromium.launch(executable_path=os.environ["HEARTH_TEST_BROWSER"])
                    page=browser.new_page(viewport={"width":1280,"height":800})
                    errors=[]
                    page.on("pageerror",lambda error:errors.append(str(error)))
                    page.goto("http://"+self.host+"/apps/audiobooks")
                    page.get_by_label("Username",exact=True).fill("owner")
                    page.get_by_label("Password",exact=True).fill("large file test password")
                    page.get_by_role("button",name="Sign in and open Audiobooks").click()
                    expect(page.locator(".brand")).to_have_text("Sketos Audiobooks")
                    expect(page.locator(".album-card .album-cover img")).to_be_visible()
                    page.get_by_role("button",name="Open Book").click()
                    expect(page.locator(".audiobook-detail .album-cover img")).to_be_visible()
                    expect(page.locator(".audiobook-detail")).to_contain_text("John Doe, Gary McGee")
                    page.get_by_role("button",name="Resume").click()
                    expect(page.locator(".audiobook-player")).to_be_visible()
                    page.wait_for_function("() => document.querySelector('audio').currentTime > 0")
                    page.get_by_role("combobox",name="Version").click()
                    page.get_by_role("option",name="Version 2 · Someone Else · 2024").click()
                    expect(page.locator(".audiobook-detail")).to_contain_text("Someone Else")
                    page.get_by_role("button",name="Edit part 1 narrators").click()
                    page.get_by_label("Narrators (one per line)").fill("New reader\nSecond reader")
                    page.get_by_role("button",name="Save",exact=True).click()
                    expect(page.locator(".audiobook-detail")).to_contain_text("New reader, Second reader")
                    page.get_by_role("button",name="Edit",exact=True).click()
                    page.get_by_role("switch",name="Set narrators for all parts").check()
                    page.get_by_label("Narrators (one per line)").fill("All Parts Reader")
                    page.get_by_role("button",name="Save",exact=True).click()
                    expect(page.locator(".audiobook-detail")).to_contain_text("All Parts Reader")
                    self.assertFalse(errors,errors)
                    browser.close()
            self.stop()
            self.start()
            self.token=self.api("login",{"user":"owner","password":"large file test password"})["token"]
            key=self.api("launch",{"app":"audiobooks"})["token"]
            self.assertEqual(len(self.request_book(key,"browse")["parts"]),3)
            self.assertEqual((root/"Audiobooks/Author/Book/Version 1/01 Part.wav").read_bytes(),audio[0])


if __name__=="__main__":unittest.main()
