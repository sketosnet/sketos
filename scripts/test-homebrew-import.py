"""Mac-only integration test. Mount a unique test image and detach only that image."""
from pathlib import Path
import os, secrets, subprocess, tempfile
from playwright.sync_api import sync_playwright, expect

with tempfile.TemporaryDirectory() as temp, sync_playwright() as pw:
    base = Path(temp)
    name = "Sketos-" + secrets.token_hex(6)
    image = base / "source.dmg"
    volume = Path("/Volumes") / name
    assert not volume.exists()
    subprocess.run(["hdiutil","create","-size","32m","-fs","HFS+","-volname",name,image],check=True)
    subprocess.run(["hdiutil","attach","-nobrowse",image],check=True)
    server = None
    try:
        folder = volume / "Camera"
        folder.mkdir()
        (folder/"private").symlink_to(base)
        (folder/"unrecognized.txt").write_text("example")
        photo = folder/"original.jpg"
        subprocess.run(["ffmpeg","-nostdin","-v","error","-f","lavfi","-i","color=blue:s=64x48","-frames:v","1",photo],check=True)
        original=photo.read_bytes()
        (folder/"duplicate.jpg").write_bytes(original)
        core=base/"core"
        server=subprocess.Popen(["target/release/hearth-server","--data",core,"--init","--port","0"],stdout=subprocess.PIPE,text=True)
        server.stdout.readline()
        url=server.stdout.readline().strip()
        browser=pw.chromium.launch(executable_path=os.environ["TEST_BROWSER"])
        page=browser.new_page()
        errors=[]
        page.on("pageerror",lambda e: errors.append(str(e)))
        page.set_default_timeout(15000)
        def click(label):
            page.get_by_role("button",name=label,exact=True).click()
        try:
            page.goto((core/"setup-link").read_text().strip())
            page.get_by_label("Administrator username").fill("tester")
            page.get_by_label("New password").fill(secrets.token_hex(16))
            click("Create server")
            expect(page.locator("#account")).to_be_visible()
            page.evaluate("""async()=>{for(const app of ['files','photos','music'])await request('set-app',{app,enabled:true});await refresh();navigate('Import')}""")
            expect(page.locator("#title")).to_have_text("Import")
            for bad in ["../Users", name+"/Camera/private", "Recovery"]:
                assert page.evaluate("""async name=>{try{await request('drive-import',{operation:'browse',name});return false}catch(e){return e.status===400||e.status===403}}""",bad)
            click("Browse drives")
            click(name)
            click("Camera")
            click("Preview this folder")
            click("Review")
            expect(page.locator("#dialog")).to_contain_text("duplicate.jpg")
            assert not list((core/"Data").rglob("*.jpg"))
            click("Start import")
            expect(page.locator("#view tr").filter(has_text="Import attached drive").locator(".activity-job-state")).to_have_text("complete",timeout=45000)
            assert photo.read_bytes()==original and (folder/"duplicate.jpg").read_bytes()==original
            assert any(f.read_bytes()==original for f in (core/"Data").rglob("*") if f.is_file())
            page.goto(url+"admin/activity")
            expect(page.locator(".activity-table")).to_be_visible()
            expect(page.get_by_text("Import attached drive")).to_have_count(0)
            click("Imports")
            expect(page.get_by_text("Import attached drive")).to_be_visible()
            for label in ["Upload photos","Import file","Import music","Scan Photos folder"]:
                click(label)
                expect(page.locator("#dialog")).to_be_visible()
                page.goto(url+"admin/import")
            assert not errors,errors
            print("Verified local drive preview, copy, original preservation, history and app shortcuts")
        except Exception:
            print(errors,page.locator("body").inner_text()[:1600])
            raise
        finally:
            browser.close()
    finally:
        if server:
            server.terminate()
            server.wait(timeout=15)
        subprocess.run(["hdiutil","detach",volume],check=True)
