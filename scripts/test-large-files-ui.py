"""Large Files controls and native downloads against a disposable server."""
import argparse
import os
import re
from pathlib import Path
import subprocess
import tempfile
from playwright.sync_api import sync_playwright,expect

def main():
    parser=argparse.ArgumentParser();parser.add_argument('server',type=Path);parser.add_argument('--browser',type=Path,required=True);args=parser.parse_args()
    with tempfile.TemporaryDirectory() as directory,sync_playwright() as pw:
        base=Path(directory);core=base/'core';nas=base/'synology';nas.mkdir();original=nas/'existing.flac';payload=b'\x01\x02large media'*(400000);original.write_bytes(payload);before=original.stat()
        server=subprocess.Popen([str(args.server.resolve()),'--init','--data',str(core),'--port','0'],stdout=subprocess.PIPE,stderr=None,text=True,env={**os.environ,'HEARTH_DEV_ASSETS':'1'})
        try:
            server.stdout.readline();server.stdout.readline();url=(core/'setup-link').read_text().strip();browser=pw.chromium.launch(executable_path=args.browser,args=['--disable-gpu'])
            try:
                page=browser.new_page();errors=[];page.on('pageerror',lambda e:errors.append(str(e)));page.set_default_timeout(15000);page.goto(url)
                page.get_by_label('Server name',exact=True).fill('Test files');page.get_by_label('Administrator username',exact=True).fill('alex');page.get_by_label('New password',exact=True).fill('large file UI test password');page.get_by_role('button',name='Create server',exact=True).click();expect(page.locator('#view')).to_have_text('Server not setup with Apps yet - contact the server admin.')
                # Simulate a stale account script retained across the Spaces upgrade.
                page.route("**/account.js",lambda route:route.fulfill(content_type="text/javascript",body=(Path(__file__).resolve().parents[1]/"web/account.js").read_text().replace("function spaceForms(","function staleForms(")),times=1)
                page.reload()
                page.locator('#account').click()
                expect(page.locator('#account-popover')).to_contain_text('Everyone')
                expect(page.locator('#account-popover')).to_contain_text('Alex')
                page.get_by_role('button',name=re.compile('Alex.*Personal')).click()
                page.get_by_role('button',name='Edit Space').click()
                page.get_by_label('Space name',exact=True).fill('Jamie')
                page.get_by_role('button',name='Save changes').click()
                page.locator('#account').click()
                expect(page.locator('#account-popover')).to_contain_text('Jamie')
                page.get_by_role('button',name='New Space',exact=True).click()
                page.get_by_label('Space name',exact=True).fill('Holidays')
                page.get_by_role('button',name='Create Space',exact=True).click()
                page.locator('#account').click()
                expect(page.locator('#account-popover')).to_contain_text('Holidays')
                page.locator('#app-toggle').click();page.locator('#app-picker').get_by_role('link',name='Admin',exact=True).click()
                page.get_by_text('Users & Spaces',exact=True).first.click()
                expect(page.locator('#view')).to_contain_text('Holidays')
                expect(page.locator('#view')).to_contain_text('Jamie')
                def manage(name):
                    page.locator('#view .line').filter(has=page.get_by_text(name,exact=True)).get_by_role('button',name='Manage').click()
                manage('Everyone')
                expect(page.get_by_role('button',name='Delete Space')).to_have_count(0)
                page.get_by_role('button',name='Edit Space').click()
                page.get_by_label('Space name',exact=True).fill('Household')
                page.get_by_label('Description (optional)').fill('Shared memories')
                page.get_by_role('button',name='Save changes').click()
                toggle=page.get_by_role('switch',name='Family sharing')
                expect(page.locator('#view')).to_contain_text('Shared memories')
                expect(toggle).to_be_checked()
                toggle.click()
                expect(page.get_by_text('Household',exact=True)).to_have_count(0)
                toggle.click()
                expect(page.get_by_text('Household',exact=True)).to_be_visible()
                manage('Holidays')
                page.get_by_role('button',name='Delete Space').click()
                page.get_by_role('button',name='Delete Space').click()
                expect(page.get_by_text('Holidays',exact=True)).to_have_count(0)
                page.evaluate("navigate('Apps')")
                page.evaluate("async()=>{await request('set-app',{app:'files',enabled:true});await refresh();}")
                music=core/'Data'/'Shared'/'Family'/'Music'
                music.mkdir(parents=True,exist_ok=True)
                (music/'recording.flac').write_bytes(payload)
                page.get_by_role('link',name='Files',exact=True).click()
                def click(label):
                    page.get_by_role('button',name=label,exact=True).click()
                click('New Space')
                page.get_by_label('Space name',exact=True).fill('Parents')
                click('Create Space')
                expect(page.get_by_role('combobox',name='Space')).to_contain_text('Parents')
                click('New folder')
                page.get_by_label('Folder name',exact=True).fill('Taxes')
                click('Create folder')
                click('Taxes')
                click('Add file')
                page.locator('#dialog input[type=file]').set_input_files({'name':'Return.pdf','mimeType':'application/pdf','buffer':b'test'})
                click('Upload')
                click('Spaces')
                expect(page.get_by_role('switch',name='Parents · Inherited')).to_be_disabled()
                page.get_by_role('switch',name='Household',exact=True).click()
                expect(page.locator('#dialog')).not_to_be_visible()
                page.get_by_role('combobox',name='Space').click()
                page.get_by_role('option',name='Household',exact=True).click()
                with page.expect_download() as doc:
                    click('Taxes/Return.pdf')
                assert doc.value.path().read_bytes()==b'test'
                click('Other files')
                page.get_by_role('button',name='Music',exact=True).click()
                page.get_by_role('button',name='recording.flac',exact=True).click()
                modal=page.locator('#dialog')
                expect(modal.locator('audio')).to_have_count(1)
                with page.expect_download() as family_download:
                    modal.get_by_role('link',name='Download',exact=True).click()
                assert family_download.value.path().read_bytes()==payload
                assert 'recording' not in family_download.value.url
                page.get_by_role('button',name='Close',exact=True).click()
                page.get_by_role('button',name='Personal',exact=True).click();page.get_by_role('button',name='Import file',exact=True).click();modal=page.locator('#dialog')
                upload=base/'camera-original.bin';upload.write_bytes(payload)
                def interrupt_second_chunk(route):
                    if route.request.method=='PATCH' and route.request.headers.get('upload-offset')=='4194304':route.fulfill(status=503,body='Upload interrupted for resume test.')
                    else:route.continue_()
                page.route('**/file-api/uploads/*',interrupt_second_chunk)
                modal.locator('input[type=file]').set_input_files(str(upload));modal.get_by_label('File name',exact=True).fill('uploaded.bin');modal.get_by_role('button',name='Save',exact=True).click();expect(page.locator('#error')).to_contain_text('Upload interrupted for resume test.')
                page.unroute('**/file-api/uploads/*',interrupt_second_chunk);page.once('dialog',lambda d:d.accept());page.get_by_role('button',name='Close',exact=True).click();page.get_by_role('button',name='Transfers',exact=True).click();modal.get_by_label('Select the same file to resume',exact=True).set_input_files(str(upload));modal.get_by_role('button',name='Resume',exact=True).click();expect(modal).not_to_be_visible(timeout=30000)
                page.locator('.item-row').filter(has_text='uploaded.bin').click();expect(modal).to_contain_text('Stored original')
                with page.expect_download() as d:modal.get_by_role('button',name='Download',exact=True).click()
                assert d.value.path().read_bytes()==payload;assert 'Bearer' not in d.value.url
                page.get_by_role('button',name='Close',exact=True).click();page.get_by_role('button',name='Register existing file',exact=True).click();modal.get_by_text('Approve another server folder',exact=True).click();modal.get_by_label('Folder on this server',exact=True).fill(str(nas));modal.get_by_label('Name',exact=True).fill('Synology');modal.get_by_role('button',name='Approve folder',exact=True).click();expect(modal.locator('select[name=root] option')).to_have_count(2)
                modal.get_by_role('combobox',name='Folder',exact=True).click();modal.get_by_role('option',name=re.compile(r'^Synology · ')).click();modal.get_by_label('File path within this folder',exact=True).fill('existing.flac');modal.get_by_role('button',name='Register file',exact=True).click();expect(modal).not_to_be_visible(timeout=30000)
                page.locator('.item-row').filter(has_text='existing.flac').click();expect(modal).to_contain_text('Registered in place');expect(modal.locator('audio')).to_have_count(1)
                with page.expect_download() as d:modal.get_by_role('button',name='Download',exact=True).click()
                assert d.value.path().read_bytes()==payload
                after=original.stat();assert (before.st_ino,before.st_mtime_ns,before.st_size)==(after.st_ino,after.st_mtime_ns,after.st_size)
                page.set_viewport_size({'width':360,'height':820});assert modal.evaluate('e=>e.scrollWidth<=e.clientWidth+1');page.get_by_role('button',name='Close',exact=True).click();page.get_by_role('button',name='Transfers',exact=True).click();expect(modal).to_contain_text('No unfinished transfers.');assert not errors,errors
            except Exception:
                print(errors,page.locator("body").inner_text());raise
            finally:browser.close()
        finally:server.terminate();server.wait(timeout=10);server.stdout.close()
    print('Resumed large upload, approved-folder registration, native download, playback source and narrow layout passed.')
if __name__=='__main__':main()
