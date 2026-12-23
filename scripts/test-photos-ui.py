"""Exercise Photos using generated media and an ephemeral loopback household."""
import argparse
import base64
import os
import plistlib
from pathlib import Path
import subprocess
import tempfile
from playwright.sync_api import sync_playwright, expect


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('server', type=Path)
    parser.add_argument('--browser', type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='hearth-photos-ui-') as directory, sync_playwright() as pw:
        base = Path(directory)
        image, video = base/'fixture.jpg', base/'fixture.mp4'
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i', 'color=c=blue:s=320x240', '-frames:v', '1', str(image)], check=True)
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i', 'testsrc=size=320x240:rate=24', '-t', '3', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', str(video)], check=True)
        subprocess.run(['exiftool','-overwrite_original','-Make=Fixture','-Model=Camera','-DateTimeOriginal=2024:03:04 05:06:07','-OffsetTimeOriginal=+05:30','-GPSLatitude=12.5','-GPSLatitudeRef=N','-GPSLongitude=45.25','-GPSLongitudeRef=E',str(image)], check=True, stdout=subprocess.DEVNULL)
        core = base/'core'
        server = subprocess.Popen([str(args.server.resolve()), '--init', '--data', str(core), '--port', '0'], stdout=subprocess.PIPE, text=True, env={**os.environ, 'HEARTH_DEV_ASSETS': '1'})
        browser = None
        try:
            server.stdout.readline(); server.stdout.readline()
            browser = pw.chromium.launch(executable_path=str(args.browser), args=['--disable-gpu'])
            page = browser.new_page()
            page.set_default_timeout(30000)
            errors = []
            page.on('pageerror', lambda e: errors.append(str(e)))
            page.goto((core/'setup-link').read_text().strip())
            page.get_by_label('Server name', exact=True).fill('Photos fixture')
            page.get_by_label('Administrator username', exact=True).fill('alex')
            page.get_by_label('New password', exact=True).fill('photos UI fixture password')
            page.get_by_role('button', name='Create server', exact=True).click()
            expect(page.locator('#view')).to_have_text('Server not setup with Apps yet - contact the server admin.')
            page.evaluate("async()=>{for(const app of ['files','photos'])await request('set-app',{app,enabled:true});await refresh();}")
            def upload(path,kind):
                page.evaluate("""async ({name,data,kind})=>{
                    const call=async (app,action,input)=>{const r=await fetch('/'+app+'-api/'+action,{method:'POST',headers:{Authorization:'Bearer '+session,'Content-Type':'application/json'},body:JSON.stringify(input)});if(!r.ok)throw Error(await r.text());return r.json();};
                    const bytes=Uint8Array.from(atob(data),c=>c.charCodeAt(0));
                    const job=await call('file','upload',{begin:{operation:crypto.randomUUID().replaceAll('-',''),name,size:bytes.length}});
                    const r=await fetch('/file-api/uploads/'+job.id,{method:'PATCH',headers:{Authorization:'Bearer '+session,'Content-Type':'application/offset+octet-stream','Upload-Offset':'0'},body:bytes});if(!r.ok)throw Error(await r.text());
                    await call('file','finish',{job:job.id});
                    let result;for(let i=0;i<200;i++){result=await call('file','job',{job:job.id});if(result.state==='complete')break;if(result.state==='error')throw Error(result.error);await new Promise(r=>setTimeout(r,50));}
                    if(result.state!=='complete')throw Error('Upload timed out');
                    const {id}=await call('photos','attach',{file:result.file,revision:1,kind});
                    window.fixtureSpace??=(await call('photos','create-album',{title:'Existing photos'})).id;
                    await call('photos','place',{id,space:window.fixtureSpace,position:kind==='photo'?0:kind==='video'?1:2});
                }""", {'name': path.name, 'data': base64.b64encode(path.read_bytes()).decode(), 'kind': kind})
            for path, kind in [(image, 'photo'), (video, 'video')]:
                upload(path,kind)
            page.get_by_role('link', name='Photos', exact=True).click()
            def photo_menu(name):
                page.get_by_role('button',name='Photos menu',exact=True).click()
                target=page.locator('#photos-menu').get_by_role('button',name=name,exact=True)
                expect(page.locator('#photos-menu')).not_to_contain_text('Personal')
                expect(target.locator('.collection-count')).to_have_text('2 items')
                target.click()
                page.locator('#dialog').get_by_role('button',name='Close',exact=True).click()
            photo_menu('Existing photos')
            expect(page.locator('.photo-card')).to_have_count(2)
            page.wait_for_function("()=>[...document.querySelectorAll('.photo-thumb')].every(i=>i.dataset.ready==='true')")
            page.get_by_role('button', name='Open fixture.jpg', exact=True).click()
            modal = page.locator('#dialog')
            page.wait_for_function("()=>document.querySelector('.photo-media')?.dataset.ready==='true'")
            modal.get_by_role('button',name='Info',exact=True).click()
            modal.get_by_role('button', name='Extract metadata', exact=True).click()
            expect(modal).to_contain_text('Fixture Camera')
            expect(modal).to_contain_text('+05:30')
            expect(modal).to_contain_text('12.5, 45.25')
            with page.expect_download() as transfer:
                modal.get_by_role('button', name='Download original', exact=True).click()
            assert transfer.value.path().read_bytes() == image.read_bytes()
            assert 'Bearer' not in transfer.value.url
            caption = modal.get_by_label('Caption', exact=True)
            caption.fill('Unsaved fixture caption')
            page.once('dialog', lambda d: d.dismiss())
            modal.locator('#modal-title').focus()
            page.keyboard.press('ArrowRight' if modal.locator('.photo-navigation [aria-label=Next]').is_enabled() else 'ArrowLeft')
            expect(caption).to_have_value('Unsaved fixture caption')
            page.once('dialog', lambda d: d.accept())
            modal.get_by_role('button', name='Close', exact=True).click()
            page.get_by_role('button', name='Open fixture.mp4', exact=True).click()
            player = modal.locator('video')
            expect(player).to_have_count(1)
            expect(modal.locator('canvas[data-preview=true]')).to_be_visible()
            expect(modal.locator('.preview-loading')).to_be_hidden()
            player.evaluate('v=>{window.fixtureVideo=v;v.muted=true;}')
            modal.locator('.video-play').click()
            expect(player).to_be_visible()
            expect(modal.locator('canvas[data-preview=true]')).to_be_hidden()
            page.wait_for_function('()=>window.fixtureVideo.currentTime>0.1')
            modal.get_by_role('button', name='Close', exact=True).click()
            page.wait_for_function('()=>window.fixtureVideo.paused && !window.fixtureVideo.getAttribute("src")')
            page.get_by_role('button', name='Open fixture.jpg', exact=True).click()
            modal.locator('#modal-title').focus()
            page.keyboard.press('ArrowRight' if modal.locator('.photo-navigation [aria-label=Next]').is_enabled() else 'ArrowLeft')
            expect(modal.locator('video')).to_have_count(1)
            def viewer_click(name):
                modal.get_by_role('button',name=name,exact=True).click()
            viewer_click('Slideshow settings')
            seconds=modal.get_by_label('Seconds per photo')
            expect(seconds).to_have_value('5')
            seconds.fill('1')
            modal.get_by_role('switch',name='Repeat slideshow').click()
            viewer_click('Start slideshow')
            expect(player).to_be_visible()
            player.focus()
            page.keyboard.press('ArrowRight' if modal.locator('.photo-navigation [aria-label=Next]').is_enabled() else 'ArrowLeft')
            expect(player).to_have_count(0)
            expect(player).to_be_visible(timeout=5000)
            # The movie lasts three seconds, longer than the photo timer.
            page.wait_for_function("()=>document.querySelector('.video-player')?.currentTime>1.25")
            expect(player).to_have_count(0,timeout=6000)
            viewer_click('Pause slideshow')
            page.wait_for_timeout(1250)
            expect(player).to_have_count(0)
            viewer_click('Close')
            page.get_by_role('button', name='Open fixture.mp4', exact=True).click()
            expect(modal.locator('.video-play')).to_be_visible()
            viewer_click('Slideshow settings')
            expect(seconds).to_have_value('1')
            expect(modal.get_by_role('switch',name='Repeat slideshow')).to_be_checked()
            modal.get_by_role('switch',name='Play videos in full').click()
            viewer_click('Start slideshow')
            expect(player).to_be_hidden()
            expect(player).to_have_count(0,timeout=5000)
            viewer_click('Close')
            page.wait_for_timeout(1250)
            expect(modal).not_to_be_visible()
            for filename, position in [('fixture.jpg', 0), ('fixture.mp4', 1)]:
                page.get_by_role('button', name='Open '+filename, exact=True).click()
                modal.get_by_role('button',name='Info',exact=True).click()
                modal.get_by_label('Space caption', exact=True).fill('Placement '+filename)
                modal.get_by_label('Position in Space', exact=True).fill(str(position))
                modal.get_by_role('button', name='Save placement', exact=True).click()
                expect(modal).not_to_be_visible()
            photo_menu('Existing photos')
            expect(page.locator('.photo-card')).to_have_count(2)
            expect(page.locator('.photo-card').first).to_contain_text('fixture.jpg')
            expect(page.locator('.photo-card').first).to_contain_text('Placement fixture.jpg')
            page.locator('.photo-card').first.get_by_role('button', name='Move later', exact=True).click()
            expect(page.locator('.photo-card').first).to_contain_text('fixture.mp4')
            page.get_by_role('button', name='Open fixture.jpg', exact=True).click()
            page.set_viewport_size({'width':360,'height':820})
            assert modal.evaluate('e=>e.scrollWidth<=e.clientWidth+1')
            modal.get_by_role('button', name='Close', exact=True).click()
            sidecar=base/'fixture.AAE'
            sidecar.write_bytes(plistlib.dumps({'adjustmentFormatIdentifier':'com.apple.photo','adjustmentFormatVersion':'1','adjustmentData':b'opaque fixture edit'}))
            upload(sidecar,'other')
            page.get_by_role('button',name='Refresh',exact=True).click()
            page.get_by_role('button',name='Open fixture.jpg',exact=True).click()
            modal.get_by_role('button',name='Info',exact=True).click()
            modal.get_by_role('combobox',name='Relationship',exact=True).click()
            modal.get_by_role('option',name='Edit sidecar',exact=True).click()
            modal.get_by_role('combobox',name='Companion',exact=True).click()
            modal.get_by_role('option',name='fixture.AAE · other',exact=True).click()
            modal.get_by_role('button',name='Link companion',exact=True).click()
            expect(modal.locator('.photo-companion')).to_contain_text('fixture.AAE')
            expect(modal).to_contain_text('have not been rendered')
            modal.get_by_role('button',name='Unlink',exact=True).click()
            expect(modal.locator('.photo-companion')).to_have_count(0)
            modal.get_by_role('button',name='Close',exact=True).click()
            page.get_by_role('button',name='Open fixture.AAE',exact=True).click()
            modal.get_by_role('button',name='Info',exact=True).click()
            modal.get_by_role('button',name='Read sidecar metadata',exact=True).click()
            expect(modal).to_contain_text('not-applied')
            modal.get_by_role('button',name='Close',exact=True).click()
            page.get_by_role('button',name='Open fixture.jpg',exact=True).click()
            modal.get_by_role('button',name='Info',exact=True).click()
            modal.get_by_role('combobox',name='Companion',exact=True).click()
            modal.get_by_role('option',name='fixture.mp4 · video',exact=True).click()
            modal.get_by_role('button',name='Link companion',exact=True).click()
            modal.get_by_role('button',name='Play Live Photo',exact=True).click()
            page.wait_for_function("()=>document.querySelector('video')?.readyState>=2")
            modal.locator('video').evaluate('async v=>{v.muted=true;await v.play();}')
            page.wait_for_function("()=>document.querySelector('video')?.currentTime>0.1")
            expect(modal.locator(".viewer-info")).to_be_visible()
            modal.get_by_role('button',name='Show as separate video',exact=True).click()
            expect(modal.get_by_role('button',name='Hide separate video',exact=True)).to_be_visible()
            page.get_by_role('button', name='Hide separate video', exact=True).click()
            modal.get_by_role('button',name='Close',exact=True).click()
            page.get_by_role('button',name='Photos menu',exact=True).click()
            page.locator('#photos-menu').get_by_role('button',name='Photos',exact=True).click()
            expect(page.get_by_role('button',name='Apply filters')).to_have_count(0)
            page.get_by_role('combobox',name='Media type').click()
            for name in ['All','Pictures','Videos','Live Photos','Screenshots']:
                expect(page.get_by_role('option',name=name,exact=True)).to_be_visible()
            page.get_by_role('option',name='Screenshots',exact=True).click()
            expect(page.locator('.empty')).to_contain_text('No matches')
            assert not errors, errors
            print('Photos thumbnails, previews, playback, exact download, navigation, dirty guard, existing Space order/placements, EXIF camera/GPS/timezone, sidecar parse/link/unlink, Live Photo playback and narrow layout passed.')
        except Exception:
            if browser:
                print(page.locator('body').inner_text())
            raise
        finally:
            if browser:
                browser.close()
            server.terminate(); server.wait(timeout=10); server.stdout.close()


if __name__ == '__main__':
    main()
