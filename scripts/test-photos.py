#!/usr/bin/env python3
"""Exercise Photos viewing with synthetic media and an isolated temporary household."""
import hashlib
import plistlib
import shutil
import uuid
import http.client
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest

import dng_fixture

BINARY=Path(sys.argv.pop(1) if len(sys.argv)>1 and not sys.argv[1].startswith('-') else 'target/debug/hearth-server').resolve()
CHUNK=4*1024*1024
GUEST_PART=8*1024*1024

class Photos(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.base=Path(self.temp.name);self.core=self.base/'core';self.process=None
        self.start(True)
        self.token=self.api('claim',{'name':'File test','user':'owner','password':'large file test password'},token=self.setup)['token']
        self.api('set-app',{'app':'files','enabled':True})
        self.api('set-app',{'app':'photos','enabled':True})
    def tearDown(self):
        if self.process is not None:self.stop()
        self.temp.cleanup()
    def start(self,fresh=False):
        args=[str(BINARY),'--data',str(self.core),'--port','0']+(['--init'] if fresh else [])
        self.process=subprocess.Popen(args,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env={**os.environ,'HEARTH_DEV_ASSETS':'0'})
        self.process.stdout.readline();url=self.process.stdout.readline().strip();self.host=url.removeprefix('http://').rstrip('/');self.setup=''
        if (self.core/'setup-link').exists():self.setup=(self.core/'setup-link').read_text().strip().split('#')[1]
    def stop(self):
        self.process.terminate();self.process.wait(timeout=10);self.process.stdout.close();self.process=None
    def request(self,method,path,body=None,headers=None,status=200,token=None):
        h={'Host':self.host,'Origin':'http://'+self.host,**(headers or {})}
        if token is None:token=getattr(self,'token','')
        if token:h['Authorization']='Bearer '+token
        conn=http.client.HTTPConnection(self.host,timeout=30);conn.request(method,path,body,h);response=conn.getresponse();data=response.read();head=dict((k.lower(),v) for k,v in response.getheaders());code=response.status;conn.close()
        self.assertIn(code,status if isinstance(status,tuple) else (status,),(path,code,data[:600]));return head,data
    def api(self,action,body=None,token=None,status=200,prefix='api'):
        _,body=self.request('POST','/'+prefix+'/'+action,json.dumps(body or {}).encode(),{'Content-Type':'application/json'},status,token)
        return json.loads(body) if status in (200,202) else body
    def files(self,action,body=None,**kw):return self.api(action,body,prefix='file-api',**kw)
    def finish(self,job):
        self.files('finish',{'job':job['id']},status=202);deadline=time.monotonic()+180;peak=0
        while time.monotonic()<deadline:
            current=self.files('job',{'job':job['id']})
            if current['state'] in ('complete','error'):return current,peak
            peak=max(peak,int(subprocess.check_output(['ps','-o','rss=','-p',str(self.process.pid)],text=True).strip()))
            time.sleep(.1)
        self.fail('Verification timed out')
    def photos(self,action,body=None,**kw):
        return self.api(action,body,prefix='photos-api',**kw)

    def upload(self,path,target=None,revision=0):
        payload=path.read_bytes()
        begin={'operation':str(uuid.uuid4()),'name':path.name,'size':len(payload)}
        if target:begin.update(target=target,revision=revision)
        job=self.files('upload',{'begin':begin})
        for offset in range(0,len(payload),CHUNK):
            self.request('PATCH','/file-api/uploads/'+job['id'],payload[offset:offset+CHUNK],
                         {'Content-Type':'application/offset+octet-stream','Upload-Offset':str(offset)},204)
        job,_=self.finish(job)
        self.assertEqual(job['state'],'complete',job)
        return job['file'],payload

    def ticket(self,id,token=None):
        h,data=self.request('POST','/photos-api/ticket',json.dumps({'id':id}),
                            {'Content-Type':'application/json'},token=token)
        cookie=h['set-cookie'].split(';')[0]
        self.assertIn('HttpOnly',h['set-cookie']);self.assertIn('SameSite=Strict',h['set-cookie'])
        self.assertIn('Path=/photos-api/media/'+id+'/',h['set-cookie'])
        result=json.loads(data)
        for field in ['url','preview','thumbnail']:
            self.assertTrue(result[field].startswith('/photos-api/media/'+id+'/'))
            self.assertNotIn(self.token,result[field]);self.assertNotIn('?',result[field])
        return result,cookie

    def guest_key(self,album,kind):
        state=self.photos('guest-create',dict(album=album,kind=kind))
        self.assertFalse(state['public'])
        link=next(row for row in state['albums'] if row['id']==album)[kind]
        address,secret=link['url'].split('#')
        self.assertEqual(address,'http://'+self.host+'/guest')
        self.assertRegex(secret,r'^[0-9a-f]{64}$')
        self.assertGreater(link['expires'],time.time())
        return secret

    def guest(self,key,action='info',body=None,status=200):
        headers={'X-Sketos-Album':key}
        return self.request('POST','/guest-api/'+action,body,headers,status,token='')[1]

    def guest_counts(self,key):
        with sqlite3.connect(self.core/'guest-albums.sqlite') as db:
            return db.execute("SELECT count,bytes FROM links WHERE digest=?",
                              (hashlib.sha256(key.encode()).digest(),)).fetchone()

    def guest_part(self,key,transfer,offset,total,data,status=200):
        headers={'X-Sketos-Album':key,'X-Sketos-Upload':transfer,
                 'Upload-Offset':str(offset),'Upload-Length':str(total)}
        _,body=self.request('POST','/guest-api/chunk',data,headers,status,token='')
        if status==200:return json.loads(body)

    def guest_status(self,key,transfer,status=200):
        return self.request('POST','/guest-api/upload-status',b'',
                            {'X-Sketos-Album':key,'X-Sketos-Upload':transfer},status,token='')

    def finish_guest(self,key,transfer,expect_error=False):
        deadline=time.monotonic()+90
        while time.monotonic()<deadline:
            headers,body=self.guest_status(key,transfer,(200,422) if expect_error else 200)
            if expect_error and 'x-sketos-reference' in headers:
                self.assertRegex(headers['x-sketos-reference'],r'^[0-9A-F]{8}$')
                self.assertIn(headers['x-sketos-reason'],('metadata','dimensions','preview'))
                return
            value=json.loads(body)
            if value=={'ok':True}:
                self.assertFalse(expect_error,'Invalid photo was accepted')
                return
            self.assertEqual(value,{'processing':True})
            time.sleep(.1)
        self.fail('Guest photo processing timed out')

    def test_guest_links_require_manager_and_reject_invalid_uploads(self):
        album=self.photos('create-album',{'title':'Winter'})['id']
        key=self.guest_key(album,'upload')
        self.api('add-user',{'user':'reader','password':'reader photos test password'})
        self.api('space-directory',{'spaces':dict(op='member',space=album,user='reader',enabled=True)})
        reader=self.api('login',{'user':'reader','password':'reader photos test password'})['token']
        self.assertNotIn(album,[row['id'] for row in self.photos('guest-links',token=reader)['albums']])
        for action in ('guest-create','guest-revoke'):
            self.photos(action,dict(album=album,kind='upload'),token=reader,status=403)
        self.photos('guest-create',dict(album='Family',kind='upload'),status=403)
        self.photos('guest-links',token=key,status=(401,403))
        self.request('POST','/guest-api/info',token='',status=403)
        self.request('POST','/guest-api/info',headers={'Origin':'https://other.invalid','X-Sketos-Album':key},token='',status=403)
        self.guest('0'*64,status=403)
        self.guest(key,'upload',b'not an image',415)
        self.guest(key,'upload',b'\xff\xd8\xff\xe0'+bytes(100),422)
        self.assertEqual(self.photos('album-items',dict(album=album))['items'],[])
        replacement=self.guest_key(album,'upload')
        self.assertNotEqual(key,replacement)
        self.guest(key,status=403)
        self.assertEqual(json.loads(self.guest(replacement))['title'],'Winter')

    def test_guest_link_restart_and_unlimited_activity(self):
        album=self.photos('create-album',{'title':'Vacation'})['id']
        upload=self.guest_key(album,'upload')
        self.stop()
        # Simulate a well-used link without uploading five GiB during CI.
        count,size=501,5*1024**3+1
        with sqlite3.connect(self.core/'guest-albums.sqlite') as db:
            db.execute('UPDATE links SET count=?,bytes=?',(count,size))
        self.start()
        self.assertEqual(json.loads(self.guest(upload))['kind'],'upload')
        image=(Path(__file__).parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        self.guest(upload,'upload',image)
        self.assertEqual(self.guest_counts(upload),(count+1,size+len(image)))
        transfer=uuid.uuid4().hex
        other=dng_fixture.dng(True)
        self.assertEqual(self.guest_part(upload,transfer,0,len(other),other),{'processing':True})
        self.finish_guest(upload,transfer)
        self.assertEqual(self.guest_counts(upload),(count+2,size+len(image)+len(other)))
        with sqlite3.connect(self.core/'guest-albums.sqlite') as db:
            db.execute('UPDATE links SET expires=1')
        self.guest(upload,status=403)
        self.guest(upload,'upload',image,403)
        self.guest_status(upload,transfer,403)
        self.guest_part(upload,transfer,0,len(other),other,403)

    def test_guest_chunked_dng_replay_and_gallery(self):
        album=self.photos('create-album',{'title':'Camera originals'})['id']
        upload=self.guest_key(album,'upload')
        transfer=uuid.uuid4().hex
        # Pad the embedded-preview fixture past the old 95 MiB ceiling.
        # Generate one part at a time and verify the complete original on disk.
        first=dng_fixture.dng(True).ljust(GUEST_PART,b'\0')
        tail=bytes(19)
        total=12*GUEST_PART+len(tail)
        expected=hashlib.sha256()
        for index in range(12):
            part=first if index==0 else bytes(GUEST_PART)
            offset=index*GUEST_PART
            expected.update(part)
            receipt=self.guest_part(upload,transfer,offset,total,part)
            self.assertEqual(receipt,{'offset':offset+GUEST_PART})
            if index==0:
                self.assertEqual(self.guest_part(upload,transfer,offset,total,part),receipt)
                self.guest_part(upload,transfer,offset,total,part[:-1]+b'x',409)
        self.assertEqual(self.guest_counts(upload),(0,0))
        self.assertEqual(self.photos('album-items',dict(album=album))['items'],[])
        offset=total-len(tail)
        expected.update(tail)
        self.assertEqual(self.guest_part(upload,transfer,offset,total,tail),{'processing':True})
        self.finish_guest(upload,transfer)
        self.assertEqual(self.guest_part(upload,transfer,offset,total,tail),{'ok':True})
        self.guest_part(upload,transfer,offset,total,b'x'*len(tail),409)
        self.assertEqual(self.guest_counts(upload),(1,total))
        item,=self.photos('album-items',dict(album=album))['items']
        original=self.core/'Data'/'Photos'/item['path']
        with original.open('rb') as f:
            actual=hashlib.sha256()
            for block in iter(lambda:f.read(1024*1024),b''):actual.update(block)
        self.assertEqual(actual.digest(),expected.digest())
        fields=self.photos('info-cached',{'id':item['id']})
        self.assertEqual(fields['Hearth:CameraModel'],'Fixture Camera')
        self.assertAlmostEqual(fields['Hearth:Location']['latitude'],40.25)
        view=self.guest_key(album,'view')
        self.guest_status(view,transfer,403)
        self.guest_part(view,transfer,offset,total,tail,403)
        position,=json.loads(self.guest(view))['photos']
        preview=self.guest(view,'preview/'+position)
        self.assertTrue(preview.startswith(b'\xff\xd8'))
        self.assertNotIn(b'Fixture Camera',preview)

    def test_guest_chunks_require_the_same_live_link(self):
        a,b=[self.photos('create-album',{'title':title})['id'] for title in ('One','Two')]
        upload,other=self.guest_key(a,'upload'),self.guest_key(b,'upload')
        transfer=uuid.uuid4().hex
        jpg=(Path(__file__).parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        first=jpg.ljust(GUEST_PART,b'\0')
        total=GUEST_PART+1
        self.guest_status(upload,transfer,409)
        self.guest_part(upload,transfer,GUEST_PART,total,b'x',409)
        self.guest_part(upload,transfer,0,total,first)
        self.guest_status(other,transfer,409)
        self.guest_part(other,transfer,GUEST_PART,total,b'x',409)
        self.guest_part(upload,transfer,GUEST_PART,total+1,b'xx',409)
        self.photos('guest-revoke',dict(album=a,kind='upload'))
        self.guest_status(upload,transfer,403)
        self.guest_part(upload,transfer,GUEST_PART,total,b'x',403)
        second=uuid.uuid4().hex
        self.guest_part(other,second,0,total,first)
        with sqlite3.connect(self.core/'guest-albums.sqlite') as db:
            db.execute('UPDATE links SET expires=1')
        self.guest_status(other,second,403)
        self.guest_part(other,second,GUEST_PART,total,b'x',403)
        for album in (a,b):
            self.assertEqual(self.photos('album-items',dict(album=album))['items'],[])

    def test_guest_contributor_label_is_scoped_and_optional(self):
        album=self.photos('create-album',{'title':'Codes'})['id']
        upload=self.guest_key(album,'upload')
        contributor=uuid.uuid4().hex
        headers={'X-Sketos-Album':upload,'X-Sketos-Contributor':contributor}
        def label():
            _,data=self.request('POST','/guest-api/info',headers=headers,token='')
            return json.loads(data)['contributor']
        guest=label()
        self.assertRegex(guest,r'^Guest [0-9A-F]{8}$')
        self.assertEqual(label(),guest)
        photo=(Path(__file__).parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        transfer=uuid.uuid4().hex
        headers['X-Sketos-Upload']=transfer
        self.request('POST','/guest-api/chunk',photo,{**headers,'Upload-Offset':'0',
                     'Upload-Length':str(len(photo))},token='')
        self.guest_status(upload,transfer,409)
        for _ in range(150):
            _,data=self.request('POST','/guest-api/upload-status',headers=headers,token='')
            if json.loads(data).get('ok'):break
            time.sleep(.1)
        else:self.fail('Timed out waiting for a labeled guest photo')
        row,=self.photos('guest-links')['albums']
        self.assertEqual(row['contributors'],[{'label':guest,'count':1}])
        item,=self.photos('album-items',dict(album=album))['items']
        self.assertIn(guest.split()[1],item.get('source') or item['name'])
        view=self.guest_key(album,'view')
        self.assertNotIn(guest.encode(),self.guest(view))
        headers['X-Sketos-Album']=self.guest_key(album,'upload')
        self.assertNotEqual(label(),guest)
        self.assertEqual(self.photos('guest-links')['albums'][0]['contributors'],[])

    def test_guest_chunk_validation_and_processing_failure(self):
        album=self.photos('create-album',{'title':'Checks'})['id']
        upload=self.guest_key(album,'upload')
        for transfer,offset,total in [('not-an-id',0,1),('A'*32,0,1),(uuid.uuid4().hex,0,0),
                                      (uuid.uuid4().hex,-1,1),(uuid.uuid4().hex,1,1),
                                      (uuid.uuid4().hex,0,GUEST_PART+1)]:
            self.guest_part(upload,transfer,offset,total,b'x',(400,409,413))
        transfer=uuid.uuid4().hex
        broken=b'\xff\xd8\xff\xe0'+bytes(100)
        self.assertEqual(self.guest_part(upload,transfer,0,len(broken),broken),{'processing':True})
        self.finish_guest(upload,transfer,expect_error=True)
        self.assertEqual(self.guest_counts(upload),(0,0))
        self.assertEqual(self.photos('album-items',dict(album=album))['items'],[])

    def test_guest_retains_private_original_and_shares_only_clean_preview(self):
        album=self.photos('create-album',{'title':'Holiday'})['id']
        upload=self.guest_key(album,'upload')
        image=self.base/'holiday.jpg'
        shutil.copyfile(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg',image)
        subprocess.run(['exiftool','-overwrite_original','-Model=Fixture Camera','-GPSLatitude=40.25',
                        '-GPSLatitudeRef=N','-GPSLongitude=73.75','-GPSLongitudeRef=W',image],check=True)
        original=image.read_bytes()
        self.assertEqual(json.loads(self.guest(upload,'upload',original)),{'ok':True})
        info=json.loads(self.guest(upload))
        self.assertEqual((info['kind'],info['photos']),('upload',[]))
        item,=self.photos('album-items',dict(album=album))['items']
        fields=self.photos('info-cached',{'id':item['id']})
        self.assertEqual(fields['Hearth:CameraModel'],'Fixture Camera')
        self.assertAlmostEqual(fields['Hearth:Location']['latitude'],40.25)
        self.assertAlmostEqual(fields['Hearth:Location']['longitude'],-73.75)
        ticket,cookie=self.ticket(item['id'])
        self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],original)
        view=self.guest_key(album,'view')
        gallery=json.loads(self.guest(view))
        self.assertEqual(gallery['kind'],'view')
        public_id,=gallery['photos']
        self.assertNotIn(item['id'],json.dumps(gallery))
        self.request('GET',ticket['url'],headers={'X-Sketos-Album':view},token='',status=401)
        self.guest(view,'upload',original,403)
        self.guest(upload,'preview/'+public_id,status=403)
        self.guest(view,'preview/'+item['id'],status=404)
        self.photos("rotate-photo",dict(id=item["id"],rotation=1))
        headers,preview=self.request("POST","/guest-api/preview/"+public_id,headers={"X-Sketos-Album":view},token="")
        self.assertEqual(headers["x-sketos-turns"],"1")
        self.assertTrue(preview.startswith(b'\xff\xd8'))
        tags=json.loads(subprocess.check_output(['exiftool','-j','-n','-GPS:All','-Model','-'],input=preview))[0]
        self.assertEqual(set(tags),{'SourceFile'})
        self.photos('guest-revoke',dict(album=album,kind='upload'))
        self.guest(upload,'upload',original,403)
        self.assertEqual(self.guest(view,'preview/'+public_id),preview)
        self.photos('tag-photos',dict(album=album,ids=[item['id']],enabled=False))
        self.guest(view,'preview/'+public_id,status=404)

    def test_guest_dng_keeps_raw_and_shares_clean_jpeg(self):
        for embedded in (False,True):
            with self.subTest(embedded=embedded):
                original=dng_fixture.dng(embedded)
                title='Bayer' if embedded else 'Linear'
                album=self.photos('create-album',{'title':title})['id']
                upload=self.guest_key(album,'upload')
                self.assertEqual(json.loads(self.guest(upload,'upload',original)),{'ok':True})
                item,=self.photos('album-items',dict(album=album))['items']
                self.assertEqual(item['kind'],'photo')
                self.assertEqual(Path(item['name']).suffix.lower(),'.dng')
                fields=self.photos('info-cached',{'id':item['id']})
                self.assertEqual(fields['Hearth:CameraModel'],'Fixture Camera')
                self.assertAlmostEqual(fields['Hearth:Location']['latitude'],40.25)
                self.assertAlmostEqual(fields['Hearth:Location']['longitude'],-73.75)
                ticket,cookie=self.ticket(item['id'])
                self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],original)
                for variant in ('thumbnail','preview'):
                    _,fresh=self.request('GET',ticket[variant]+'?refresh=true',headers={'Cookie':cookie},token='')
                    self.assertTrue(fresh.startswith(b'\xff\xd8'))
                    size=subprocess.check_output(['exiftool','-s3','-ImageSize','-'],input=fresh).strip()
                    self.assertEqual(size,b'80x60' if embedded else b'64x48')
                view=self.guest_key(album,'view')
                position,=json.loads(self.guest(view))['photos']
                preview=self.guest(view,'preview/'+position)
                tags,=json.loads(subprocess.check_output([
                    'exiftool','-j','-n','-FileType','-GPS:All','-Model','-'
                ],input=preview))
                self.assertEqual(tags['FileType'],'JPEG')
                self.assertEqual(set(tags),{'SourceFile','FileType'})

    def test_guest_multi_image_jpeg(self):
        album=self.photos('create-album',{'title':'JPEG'})['id']
        upload=self.guest_key(album,'upload')
        # Some cameras append a second JPEG. Keep both images in the original.
        jpg=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        self.guest(upload,'upload',jpg+jpg)
        item,=self.photos('album-items',dict(album=album))['items']
        ticket,cookie=self.ticket(item['id'])
        self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],jpg+jpg)
        view=self.guest_key(album,'view')
        position,=json.loads(self.guest(view))['photos']
        self.assertEqual(self.guest(view,'preview/'+position).count(b'\xff\xd8'),1)

    def test_guest_dng_rejects_plain_tiff_and_missing_pixels(self):
        album=self.photos('create-album',{'title':'Raw photos'})['id']
        upload=self.guest_key(album,'upload')
        self.guest(upload,'upload',dng_fixture.rgb_tiff(),(415,422))
        # Leave the valid DNG directory and camera tags, but strip all pixel data.
        raw=dng_fixture.dng()
        tags,=json.loads(subprocess.check_output(['exiftool','-j','-n','-StripOffsets','-'],input=raw))
        offset=int(str(tags['StripOffsets']).split()[0])
        head,_=self.request('POST','/guest-api/upload',raw[:offset],{'X-Sketos-Album':upload},422,token='')
        self.assertEqual(head['x-sketos-reason'],'preview')
        reference=head['x-sketos-reference']
        self.assertRegex(reference,r'^[0-9A-F]{8}$')
        entries=next(log['entries'] for log in self.api('logs')['sections'] if log['id']=='media')
        message,=[row['message'] for row in entries if reference in row['message']]
        self.assertIn('preview',message)
        self.assertIn('dng',message)
        self.assertIn('422',message)
        for private in (upload,album,'Raw photos','Fixture Camera','40.25','-73.75'):
            self.assertNotIn(private,message)
        self.assertEqual(self.photos('album-items',dict(album=album))['items'],[])
        self.assertEqual(self.guest_counts(upload),(0,0))

    def test_guest_view_is_a_snapshot_and_can_be_revoked_independently(self):
        album=self.photos('create-album',{'title':'Reunion'})['id']
        upload=self.guest_key(album,'upload')
        fixtures=Path(__file__).resolve().parents[1]/'tests/fixtures'
        self.guest(upload,'upload',(fixtures/'photos-live.jpg').read_bytes())
        view=self.guest_key(album,'view')
        before=json.loads(self.guest(view))['photos']
        self.assertEqual(len(before),1)
        png=subprocess.check_output(['ffmpeg','-nostdin','-v','error','-i',fixtures/'photos-live.jpg',
                                     '-frames:v','1','-c:v','png','-f','image2pipe','pipe:1'])
        self.guest(upload,'upload',png)
        self.assertEqual(json.loads(self.guest(view))['photos'],before)
        refreshed=self.guest_key(album,'view')
        self.guest(view,status=403)
        self.assertEqual(len(json.loads(self.guest(refreshed))['photos']),2)
        self.photos('guest-revoke',dict(album=album,kind='view'))
        self.guest(refreshed,status=403)
        self.assertEqual(json.loads(self.guest(upload))['kind'],'upload')
        if shutil.which('heif-dec') or shutil.which('heif-convert'):
            self.guest(upload,'upload',(fixtures/'photos.heic').read_bytes())
            self.assertEqual(len(self.photos('album-items',dict(album=album))['items']),3)

    def test_tags_exif_and_edits_while_batch_scan_runs(self):
        media=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        self.request('POST','/photos-api/upload/Personal.jpg',media)
        photo=self.photos('library')['items'][0]['id']
        self.assertEqual(self.photos('add-photo-tag',{'id':photo,'tag':'Family Trip'})['items'][0]['name'],'Family Trip')
        self.assertEqual(self.photos('tags')['items'][0]['count'],1)
        self.assertEqual(self.photos('tag-page',{'tag':'family trip'})['items'][0]['id'],photo)
        self.api('add-user',{'user':'reader','password':'tag reader test password'})
        reader=self.api('login',{'user':'reader','password':'tag reader test password'})['token']
        self.assertEqual(self.photos('tags',token=reader)['items'],[])
        self.photos('photo-tags',{'id':photo},token=reader,status=(403,409))
        space=self.api('space-directory',{'spaces':dict(op='create',name='Trips',apps=['photos'])})['id']
        self.api('space-directory',{'spaces':dict(op='member',space=space,user='reader',enabled=True)})
        self.photos('tag-photos',{'space':space,'ids':[photo],'enabled':True})
        self.assertEqual(self.photos('tags',token=reader)['items'][0]['count'],1)
        self.photos('add-photo-tag',{'id':photo,'tag':'Shared edit'},token=reader)
        self.assertEqual(len(self.photos('photo-tags',{'id':photo})['items']),2)
        self.api('space-directory',{'spaces':dict(op='member',space=space,user='reader',enabled=False)})
        self.assertEqual(self.photos('tags',token=reader)['items'],[])
        self.photos('remove-photo-tag',{'id':photo,'tag':'Family Trip'},token=reader,status=(403,409))
        basic=self.photos('info-cached',{'id':photo})
        self.assertEqual(basic['Hearth:FileSize'],len(media))
        self.assertEqual(set(basic),{'Hearth:FileSize','Hearth:Captured','Hearth:Location','Hearth:CameraModel','Hearth:CameraMake','Hearth:CameraSerial','Hearth:Width','Hearth:Height'})
        self.photos('info-cached',{'id':photo},token=reader,status=(403,409))
        tags=self.photos('info',{'id':photo})
        self.assertEqual(tags,self.photos('info',{'id':photo}))
        basic=self.photos('info-cached',{'id':photo})
        self.assertGreater(int(basic['Hearth:Width']),0)
        self.assertGreater(int(basic['Hearth:Height']),0)
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            self.assertEqual(db.execute('SELECT count(*) FROM photo_exif_cache').fetchone()[0],1)
        ticket,cookie=self.ticket(photo)
        self.assertTrue(self.request('GET',ticket['preview']+'?refresh=true',headers={'Cookie':cookie},token='')[1].startswith(b'\xff\xd8'))
        drop=self.core/'Data'/'Photos'/'Batch'
        drop.mkdir()
        for n in range(80):
            (drop/f'Image-{n:03}.jpg').write_bytes(media+str(n).encode())
        self.photos('scan',{'folder':'Batch'})
        deadline=time.monotonic()+120
        latencies=[]
        edits_during_scan=0
        file_results=set()
        while time.monotonic()<deadline:
            status=self.photos('scan-status')
            if not status.get('active'):break
            t=time.monotonic()
            self.photos('library',{'part':'items'})
            self.photos('add-photo-tag',{'id':photo,'tag':'During scan'})
            self.photos('remove-photo-tag',{'id':photo,'tag':'During scan'})
            latencies.append(time.monotonic()-t)
            if self.photos('scan-status').get('active'):edits_during_scan+=1
            activity=self.api('operations')
            active=next((i for i in activity['items'] if i.get('title')=='Photo scan' and i.get('state')=='running'),None)
            if active and active.get('fileWindow'):
                window=active['fileWindow']
                self.assertLessEqual(len(window),101)
                self.assertEqual([f['id'] for f in window],sorted(f['id'] for f in window))
                self.assertTrue(all(f['path'].startswith('Batch/') for f in window))
                file_results.update(f['result'] for f in window)
            time.sleep(.1)
        self.assertFalse(status.get('active'),status)
        self.assertEqual(status.get('added'),80,status)
        self.assertEqual(status.get('failed'),0,status)
        self.assertGreater(edits_during_scan,0)
        self.assertTrue({'added','current','pending'}<=file_results,file_results)
        self.assertLess(max(latencies),3.5,latencies)
        print(f"Concurrent scan browse and two tag edits: {len(latencies)} samples; max {max(latencies):.3f}s",flush=True)
        self.assertFalse(drop.exists())
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            self.assertEqual(db.execute('SELECT count(*) FROM shared_batch_changes').fetchone()[0],0)

    def test_managed_trash_purge_keeps_hash_and_skips_reimport(self):
        payload=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        digest=hashlib.sha256(payload).hexdigest()
        root=self.core/'Data'/'Photos'
        root.mkdir(parents=True,exist_ok=True)
        drop=root/'First';drop.mkdir();(drop/'Original.jpg').write_bytes(payload)
        def scan(folder):
            self.photos('scan',{'folder':folder})
            until=time.monotonic()+90
            while time.monotonic()<until:
                status=self.photos('scan-status')
                if not status.get('active'):return status
                time.sleep(.1)
            self.fail('Scan timed out')
        self.assertEqual(scan('First')['added'],1)
        photo=self.photos('library')['items'][0]
        original=root/photo['path']
        self.photos('trash-photo',{'id':photo['id']})
        usage=self.photos('visual-trash')['usage']
        self.assertEqual(usage['count'],1,usage);self.assertEqual(usage['bytes'],len(payload))
        self.assertTrue(original.exists())
        h={'X-Hearth-Space':'Family'}
        reply=json.loads(self.request('POST','/photos-api/upload/Copy.jpg',payload,headers=h)[1])
        self.assertEqual(reply['previously_deleted'],1,reply)
        self.assertEqual(reply['added'],0)
        copy=root/'Second';copy.mkdir();(copy/'Copy.jpg').write_bytes(payload)
        self.assertEqual(scan('Second')['previously_deleted'],1)
        self.assertTrue((copy/'Copy.jpg').exists())
        queued=self.photos('start-purge')
        self.assertTrue(queued['active'],queued)
        deadline=time.monotonic()+90
        while time.monotonic()<deadline:
            purge=self.photos('purge-status')
            if not purge.get('active'):break
            time.sleep(.1)
        self.assertEqual(purge['state'],'complete',purge);self.assertEqual(purge['removed'],1,purge)
        self.assertFalse(original.exists())
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            self.assertEqual(db.execute("SELECT state,digest,original_path FROM photo_shared WHERE id=?",(photo['id'],)).fetchone(),('deleted',digest,None))
        self.assertEqual(self.photos('visual-trash')['usage']['bytes'],0)
        self.assertEqual(scan('Second')['previously_deleted'],1)
        reply=json.loads(self.request('POST','/photos-api/upload/Again.jpg',payload,headers=h)[1])
        self.assertEqual(reply['previously_deleted'],1)
        rules=self.photos('naming');self.assertFalse(rules['reimport_deleted'])
        self.photos('save-naming',{'naming':dict(rules,reimport_deleted=True)})
        self.assertEqual(scan('Second')['added'],1)
        reply=json.loads(self.request('POST','/photos-api/upload/Again.jpg',payload,headers={**h,'X-Hearth-Reimport-Deleted':'true'})[1])
        self.assertEqual(reply['added'],1)
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            self.assertEqual(db.execute("SELECT count(*) FROM photo_shared WHERE digest=? AND state='deleted'",(digest,)).fetchone()[0],1)
        self.assertEqual(self.photos('library')['total'],2)

    def test_failed_scan_files_move_to_review_after_retries(self):
        root=self.core/'Data'/'Photos'
        drop=root/'Drop';drop.mkdir(parents=True)
        bad=b'This is not a JPEG.'
        (drop/'Broken.jpg').write_bytes(bad)
        (drop/'Valid.jpg').write_bytes((Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes())
        def scan(folder):
            self.photos('scan',{'folder':folder})
            until=time.monotonic()+60
            while time.monotonic()<until:
                status=self.photos('scan-status')
                if not status.get('active'):return status
                time.sleep(.1)
            self.fail('Scan timed out')
        status=scan('Drop')
        self.assertEqual(status['failed'],1,status)
        self.assertEqual(status['added'],1,status)
        self.assertFalse(drop.exists())
        review=root/'Review'/'Drop'/'Broken.jpg'
        self.assertEqual(review.read_bytes(),bad)
        self.assertEqual(scan('')['failed'],0)
        self.assertEqual(review.read_bytes(),bad)
        self.assertEqual(scan('Review')['failed'],1)
        self.assertEqual(review.read_bytes(),bad)

    def test_exact_video_scan(self):
        media=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.mov').read_bytes()
        path=self.core/'Data'/'Photos'/'Movies'
        path.mkdir(parents=True)
        for name in ['first.mov','other.mov']:
            (path/name).write_bytes(media)
        self.photos('save-naming',dict(naming=dict(self.photos('naming'),delete_duplicates=True)))
        self.photos('scan',dict(folder='Movies'))
        for _ in range(200):
            job=self.photos('scan-status')
            if not job.get('active'):break
            time.sleep(.05)
        self.assertEqual(job['duplicates'],1,job)
        self.assertEqual([f.read_bytes() for f in path.parent.rglob('*.mov')],[media])

    def test_place_access(self):
        self.api('add-user',{'user':'reader','password':'reader photos test password'})
        reader=self.api('login',{'user':'reader','password':'reader photos test password'})['token']
        image=self.base/'gps.jpg'
        shutil.copyfile(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg',image)
        subprocess.run(['exiftool','-overwrite_original','-GPSLatitude=40.25','-GPSLatitudeRef=N','-GPSLongitude=73.75','-GPSLongitudeRef=W',image],check=True)
        self.request('POST','/photos-api/upload/gps.jpg',image.read_bytes())
        place=dict(title='Lake',latitude=40.25,longitude=-73.75,radius=100)
        self.photos('save-place',place,token=reader,status=403)
        self.photos('save-place',place)
        self.photos('save-place',dict(place,latitude=50))
        # Simulate an original indexed before GPS backfill was introduced.
        self.stop()
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            db.execute('DELETE FROM photo_coordinates')
        self.start()
        self.token=self.api('login',{'user':'owner','password':'large file test password'})['token']
        reader=self.api('login',{'user':'reader','password':'reader photos test password'})['token']
        for _ in range(100):
            if not self.photos('places')['pending']:break
            time.sleep(.1)
        group=self.photos('places')['items'][0]
        self.assertEqual((group['photos'],len(group['locations'])),(1,2))
        self.assertEqual(self.photos('places',token=reader)['items'],[])
        self.assertEqual(self.photos('library',dict(place='Lake'),token=reader)['total'],0)
        self.photos('tag-photos',dict(space='Family',ids=[group['cover']],enabled=True))
        visible=self.photos('places',token=reader)['items'][0]
        self.assertEqual((visible['name'],visible['locations']),('Lake',[]))
        self.assertEqual(self.photos('library',dict(place='Lake',filter='photo'),token=reader)['total'],1)
        self.assertEqual(self.photos('info',dict(id=group['cover']),token=reader)['Hearth:Location']['name'],'Lake')
        self.photos('tag-photos',dict(space='Family',ids=[group['cover']],enabled=False))
        self.assertEqual(self.photos('places',token=reader)['items'],[])
        for location in group['locations']:
            self.photos('delete-place',dict(id=location['id']))
        self.assertEqual(self.photos('places')['items'],[])
        self.assertEqual(self.photos('library')['total'],1)

    def test_upload_history_follows_uploader(self):
        self.api('add-user',{'user':'reader','password':'reader photos test password'})
        reader=self.api('login',{'user':'reader','password':'reader photos test password'})['token']
        jpg=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        self.request('POST','/photos-api/upload/mine.jpg',jpg)
        self.request('POST','/photos-api/upload/theirs.jpg',jpg,token=reader)
        private=self.photos('history',token=reader)['items']
        self.assertEqual([r['label'] for r in private],['theirs.jpg'])
        self.assertTrue(private[0]['upload'])
        self.assertEqual([r['label'] for r in self.photos('history')['items']],['mine.jpg'])
        self.assertNotIn('theirs.jpg',str(self.api('operations')))

    def test_background_media_coverage(self):
        fixtures=Path(__file__).resolve().parents[1]/'tests/fixtures'
        jpg=(fixtures/'photos-live.jpg').read_bytes()
        mov=(fixtures/'photos-live.mov').read_bytes()
        self.request('POST','/photos-api/upload/private.jpg',jpg)
        self.request('POST','/photos-api/upload/shared.jpg',jpg,{'X-Hearth-Space':'Family'})
        self.request('POST','/photos-api/upload/shared.mov',mov,{'X-Hearth-Space':'Family'})
        def restart_and_check():
            self.stop();self.start()
            self.token=self.api('login',{'user':'owner','password':'large file test password'})['token']
            for _ in range(100):
                status=self.api('operations')['coverage']
                if status and status.get('state')=='idle':break
                time.sleep(.2)
            self.assertEqual(status['total'],3,status)
            self.assertEqual(status['ready'],[3,3],status)
            self.assertEqual(status['failed'],[0,0])
            self.assertNotIn('private.jpg',str(status))
            return {f:f.stat().st_mtime_ns for f in self.core.rglob('photos-cache/*.jpg')}
        files=restart_and_check()
        self.assertEqual(len(files),4)
        self.assertEqual(restart_and_check(),files)
        missing=next(iter(files))
        missing.unlink()
        restored=restart_and_check()
        self.assertNotEqual(restored[missing],files[missing])

    def test_background_pause_and_scan_priority(self):
        data=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        self.api('set-photo-background',{'enabled':False})
        self.request('POST','/photos-api/upload/private.jpg',data)
        item=self.photos('library')['items'][0]
        self.stop();self.start()
        self.token=self.api('login',{'user':'owner','password':'large file test password'})['token']
        self.assertTrue(self.api('operations')['photoBackgroundPaused'])
        def wait_coverage(state,timeout=20):
            until=time.monotonic()+timeout
            while time.monotonic()<until:
                coverage=self.api('operations')['coverage']
                if coverage and coverage.get('state')==state:return coverage
                time.sleep(.15)
            self.fail(f'Expected {state}, got {coverage}')
        self.assertEqual(wait_coverage('paused')['ready'],[0,0])
        ticket,cookie=self.ticket(item['id'])
        _,preview=self.request('GET',ticket['thumbnail'],headers={'Cookie':cookie},token='')
        self.assertTrue(preview.startswith(b'\xff\xd8'))
        # Queue a real multi-file scan while automatic generation is manually paused.
        drop=self.core/'Data'/'Photos'/'Drop';drop.mkdir(parents=True)
        for index in range(80):
            (drop/f'{index}.jpg').write_bytes(data+str(index).encode())
        scan=self.photos('scan',{'folder':'Drop'})
        deadline=time.monotonic()+10
        while time.monotonic()<deadline and self.photos('scan-status')['state']!='running':
            time.sleep(.05)
        self.assertEqual(self.photos('scan-status')['state'],'running')
        self.api('set-photo-background',{'enabled':True})
        wait_coverage('scan-priority')
        self.api('cancel-operation',{'operation':'scan:'+scan['id']})
        deadline=time.monotonic()+15
        while time.monotonic()<deadline and self.photos('scan-status')['active']:
            time.sleep(.1)
        self.assertFalse(self.photos('scan-status')['active'])
        # After the queue empties, the remaining preview runs without another resume.
        deadline=time.monotonic()+35
        while time.monotonic()<deadline:
            coverage=self.api('operations')['coverage']
            if coverage and coverage['state'] in ('idle','running') and coverage['ready'][1]>=1:break
            time.sleep(.25)
        self.assertGreaterEqual(coverage['ready'][1],1,coverage)
        self.assertFalse(self.api('operations')['photoBackgroundPaused'])

    def test_three_photo_slots(self):
        data=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        ids=[uuid.uuid4().hex for _ in range(4)]
        def send(index,start,end,status):
            return self.request('POST','/photos-api/chunks/clip.jpg',data[start:end],{
                'X-Hearth-Upload':ids[index],'X-Hearth-Batch':ids[index],
                'Upload-Length':str(len(data)),'Upload-Offset':str(start)},status)[1]
        for i in range(3):send(i,0,50,200)
        self.assertFalse(self.photos('upload-ready')['ready'])
        send(3,0,50,423)
        jobs=[j for j in self.api('operations')['items'] if j['title']=='Photo upload']
        self.assertEqual(len(jobs),3)
        self.api('cancel-operation',{'operation':'photo:'+ids[1]})
        for _ in range(50):
            if self.photos('upload-ready')['ready']:break
            time.sleep(.1)
        send(1,50,None,409)
        send(3,0,50,200)
        receipts=[json.loads(send(i,50,None,202))['receipt'] for i in (0,2,3)]
        for receipt in receipts:
            for _ in range(200):
                _,result=self.request('GET','/photos-api/upload-status/'+receipt,status=(200,202))
                if result:break
                time.sleep(.1)
            self.assertEqual(json.loads(result)['added'],1)
        self.assertEqual(self.photos('library')['total'],3)

    def test_chunk_order_authorization_and_cancel(self):
        self.api('add-user',{'user':'reader','password':'reader test password'})
        reader=self.api('login',{'user':'reader','password':'reader test password'})['token']
        data=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        headers={'X-Hearth-Upload':uuid.uuid4().hex,'X-Hearth-Batch':uuid.uuid4().hex,'Upload-Length':str(len(data))}
        def send(offset,part,status=200,token=None,**extra):
            return self.request('POST','/photos-api/chunks/test.jpg',part,
                {**headers,'Upload-Offset':str(offset),**extra},status,token)[1]
        send(1,data[1:],409)
        self.assertEqual(json.loads(send(0,data[:50]))['offset'],50)
        self.assertEqual(self.photos('library')['total'],0)
        send(50,data[50:],409,reader)
        send(50,data[50:],409,**{'X-Hearth-Space':'Family'})
        send(51,data[51:],409)
        send(50,data,400)
        send(50,data[50:],409,**{'Upload-Length':str(len(data)+1)})
        receipt=json.loads(send(50,data[50:],202))['receipt']
        url='/photos-api/upload-status/'+receipt
        self.request('GET',url,status=404,token=reader)
        for _ in range(100):
            _,result=self.request('GET',url,status=(200,202))
            if result:break
            time.sleep(.1)
        self.assertEqual(json.loads(result)['added'],1)
        self.assertEqual(self.photos('library')['total'],1)
        self.assertEqual(self.photos('library',token=reader)['total'],0)
        send(50,data[50:],409)
        headers['X-Hearth-Upload']=uuid.uuid4().hex
        send(0,data[:50],**{'Upload-Length':str(5*1024**3)})
        job=next(j for j in self.api('operations')['items'] if j['title']=='Photo upload')
        self.assertEqual((job['done'],job['total']),(50,5*1024**3))
        self.api('cancel-operation',{'operation':job['id']})
        for _ in range(60):
            if not list((self.core/'Data'/'Photos').glob('.import-*')):break
            time.sleep(.1)
        self.assertFalse(list((self.core/'Data'/'Photos').glob('.import-*')))
        self.assertEqual(self.photos('library')['total'],1)

    def test_photo_spaces_private_upload_and_revocation(self):
        self.api('add-user',{'user':'reader','password':'reader test password'})
        reader=self.api('login',{'user':'reader','password':'reader test password'})['token']
        def directory(op,**fields):
            return self.api('space-directory',{'spaces':dict(op=op,**fields)})
        def library(token=None,**fields):
            return self.photos('library',fields,token=token)
        space=directory('create',name=' Trips ',apps=['photos'])['id']
        self.api('space-directory',{'spaces':dict(op='create',name='trips',apps=['files'])},status=(400,409))
        directory('member',space=space,user='reader',enabled=True)
        content=(Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes()
        self.request('POST','/photos-api/upload/Screenshot_2020.jpg',content)
        self.assertEqual(library(reader)['total'],0)
        self.assertEqual(library(space='Family')['total'],0)
        item=library(filter='screenshot')['items'][0]
        self.assertEqual(library()['total'],1)
        self.assertEqual(self.photos('menu-counts')['library'],1)
        self.assertEqual(self.photos('shared')['total'],0)
        self.photos('ticket',{'id':item['id']},token=reader,status=(403,404,409))
        self.photos('tag-photos',{'space':space,'ids':[item['id']],'enabled':True})
        self.assertEqual(library(reader)['total'],1)
        self.assertEqual(library()['total'],1)
        self.assertEqual(self.photos('space-items',{'space':space},token=reader)['items'][0]['id'],item['id'])
        ticket,cookie=self.ticket(item['id'],reader)
        self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],content)
        self.photos('tag-photos',{'space':'Family','ids':[item['id']],'enabled':True},token=reader,status=409)
        directory('rename',space=space,name='Trips',apps=['notes'])
        self.assertEqual(library(reader)['total'],0)
        self.photos('space-items',{'space':space},token=reader,status=409)
        self.request('GET',ticket['url'],headers={'Cookie':cookie},token='',status=(401,403,404,409))
        directory('enable-app',space=space,apps=['photos'])
        self.assertEqual(library(reader)['total'],1)
        directory('member',space=space,user='reader',enabled=False)
        self.assertEqual(library(reader)['total'],0)
        for enabled in (True,False):
            self.photos('tag-photos',{'space':'Family','ids':[item['id']],'enabled':enabled})
            self.assertEqual(library(reader)['total'],int(enabled))
            self.assertEqual(library()['total'],1)
        self.photos('scan',{'folder':''})
        for _ in range(100):
            if not self.photos('scan-status').get('active'):break
            time.sleep(.05)
        self.assertEqual(library(reader)['total'],0)
        self.assertEqual(library()['total'],1)

    def test_viewer_trash_preserves_private_live_pair_and_permissions(self):
        fixtures=Path(__file__).resolve().parents[1]/'tests'/'fixtures'
        self.api('add-user',{'user':'reader','password':'trash fixture reader password'})
        reader=self.api('login',{'user':'reader','password':'trash fixture reader password'})['token']
        for name in ('photos-live.jpg','photos-live.mov'):
            self.request('POST','/photos-api/upload/'+name,(fixtures/name).read_bytes(),token=reader)
        tile=self.photos('library',token=reader)['items'][0]
        self.assertTrue(tile['owned'])
        self.assertTrue(tile['motion'])
        self.photos('trash-photo',{'id':tile['id']},status=409)
        result=self.photos('trash-photo',{'id':tile['id']},token=reader)
        self.assertEqual(set(result['ids']),{tile['id'],tile['motion']})
        self.assertEqual(self.photos('library',token=reader)['total'],0)
        self.assertEqual(self.photos('visual-trash',token=reader)['items'][0]['id'],tile['id'])
        self.assertEqual(self.photos('visual-trash')['items'],[])
        self.photos('restore-visual',{'id':tile['id']},status=409)
        self.photos('restore-visual',{'id':tile['id']},token=reader)
        restored=self.photos('library',token=reader)['items'][0]
        self.assertEqual(restored['motion'],tile['motion'])
        self.assertEqual(self.photos('library')['total'],0)
        for id,name in [(tile['id'],'photos-live.jpg'),(tile['motion'],'photos-live.mov')]:
            self.assertEqual(self.request('GET',f'/photos-api/media/{id}/original',token=reader)[1],(fixtures/name).read_bytes())

    def test_originals_usage(self):
        root=self.core/'Data'
        samples=['Photos/Unsorted.JPG','Photos/live.mov','Movies/title.mp4','Audiobooks/part.mp3',
                 'Shared/Family/Music/song.mp3','Files/report.pdf','Files/archive.zip','People/contact.txt']
        for index,name in enumerate(samples,1):
            path=root/name
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_bytes(bytes(index))
        os.link(root/samples[0],root/'copy.jpg')
        (root/'outside').symlink_to(self.base)
        (root/'.hidden').write_bytes(bytes(55))
        self.api('add-user',{'user':'reader','password':'reader photos test password'})
        reader=self.api('login',{'user':'reader','password':'reader photos test password'})['token']
        for action in ['measure-storage','storage-usage']:
            self.api(action,token=reader,status=403)
        cache=self.core/'Meta'/'photos-cache'
        cache.mkdir(exist_ok=True)
        (cache/'test-320-v1.jpg').write_bytes(bytes(27))
        (cache/'test-1600-v1.jpg').write_bytes(bytes(55))
        report=self.api('measure-storage')
        for _ in range(100):
            if report['state']!='running':break
            time.sleep(.02)
            report=self.api('storage-usage')
        self.assertEqual(report['state'],'complete')
        self.assertGreaterEqual(report['files'],11)
        self.assertTrue(report['shared'])
        self.assertEqual(report['originalsDisk'],report['libraryDisk'])
        self.assertGreater(report['libraryDisk']['capacity'],0)
        self.assertGreaterEqual(report['libraryDisk']['available'],0)
        library={i['name']:i['bytes'] for i in report['library']}
        self.assertGreater(library['Database'],0)
        self.assertEqual(library['Thumbnails'],27)
        self.assertEqual(library['Previews'],55)
        self.assertEqual({i['name']:i['bytes'] for i in report['categories']},
                         dict(Photos=1,Videos=2,Movies=3,Audiobooks=4,Music=5,Documents=6,Files=7,Misc=8))
        self.assertNotIn('Unsorted',str(report))
        self.assertEqual(report,self.api('storage-usage'))

    def test_activity_transfers(self):
        self.api('add-user',{'user':'reader','password':'reader photos test password'})
        reader=self.api('login',{'user':'reader','password':'reader photos test password'})['token']
        job=self.files('upload',{'begin':{'operation':str(uuid.uuid4()),'name':'private.jpg','size':100}},token=reader)
        operation={'operation':'file:'+job['id']}
        self.api('operations',token=reader,status=403)
        self.api('cancel-operation',operation,token=reader,status=403)
        items=self.api('operations')['items']
        self.assertNotIn('private.jpg',str(items))
        item=next(i for i in items if i['id']==operation['operation'])
        self.assertEqual((item['label'],item['total'],item['state']),('reader',100,'paused'))
        self.api('cancel-operation',operation)
        self.assertEqual(self.files('job',{'job':job['id']},token=reader)['state'],'cancelled')
        self.api('cancel-operation',operation,status=409)

    def test_shared_queue_recovers_without_signin(self):
        root=self.core/'Data'/'Photos'
        drop=root/'Incoming'
        nested=drop/'Camera'/'DCIM'
        nested.mkdir(parents=True)
        jpg=self.base/'generated.jpg'
        subprocess.run(['ffmpeg','-nostdin','-v','error','-f','lavfi','-i','color=blue:s=64x48','-frames:v','1',jpg],check=True)
        for i in range(12):
            shutil.copyfile(jpg,nested/f'copy{i}.jpg')
        scan=self.photos('scan',{'folder':'Incoming'})
        self.assertFalse(scan['delete_duplicates'])
        cleanup=self.photos('start-cleanup')
        self.assertEqual(cleanup['state'],'queued')
        items=self.api('operations')['items']
        self.assertEqual([i['id'] for i in items if 'job' in i],['scan:'+scan['id'],'cleanup:'+cleanup['id']])
        self.assertEqual(items[-1]['state'],'queued')
        self.api('cancel-operation',{'operation':'cleanup:'+cleanup['id']})
        self.assertEqual(self.photos('cleanup-status')['state'],'stopped')
        self.assertTrue(any(j['id']=='cleanup:'+cleanup['id'] for j in self.api('operations')['past']))
        replacement=self.photos('start-cleanup')
        self.assertNotEqual(replacement['id'],cleanup['id'])
        self.api('cancel-operation',{'operation':'cleanup:'+cleanup['id']},status=409)
        cleanup=replacement
        self.assertEqual(self.photos('scan',{'folder':'Incoming'})['id'],scan['id'])
        deadline=time.monotonic()+30
        while len(list(nested.glob('*.jpg')))>10 and time.monotonic()<deadline:
            time.sleep(.04)
        self.assertTrue(list(nested.glob('*.jpg')))
        self.assertTrue(list((root/'Undated').glob('*.jpg')))
        self.process.kill()
        self.process.wait(timeout=10)
        self.process.stdout.close()
        self.process=None
        # Simulate active jobs saved before the automatic organizer was removed.
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            db.execute("UPDATE shared_jobs SET config=json_set(config,'$[1].organize',json('false'))")
        self.start()
        deadline=time.monotonic()+60
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            while time.monotonic()<deadline:
                jobs=[json.loads(row[0]) for row in db.execute('SELECT status FROM shared_jobs ORDER BY seq')]
                if len(jobs)==2 and all(not j['active'] for j in jobs):break
                time.sleep(.1)
            self.assertEqual([j['state'] for j in jobs],['complete','complete'],jobs)
            self.assertEqual(jobs[0]['added'],12)
            self.assertEqual(jobs[0]['pruned'],3)
            self.assertEqual(jobs[1]['removed'],11)
            self.assertEqual(db.execute('SELECT count(*) FROM shared_changes').fetchone()[0],0)
            self.assertEqual(db.execute('SELECT count(*) FROM photo_shared').fetchone()[0],1)
        self.assertFalse(drop.exists())
        self.assertEqual([p.read_bytes() for p in root.rglob('*') if p.is_file()],[jpg.read_bytes()])

    def test_resume_and_queue_scans_with_independent_settings(self):
        root=self.core/'Data'/'Photos'
        root.mkdir(parents=True,exist_ok=True)
        source=self.base/'sample.jpg'
        subprocess.run(['ffmpeg','-nostdin','-v','error','-f','lavfi','-i','color=blue:s=64x48','-frames:v','1',source],check=True)
        for folder,count in [('Holding',40),('Library',3),('Import 2',2)]:
            (root/folder).mkdir()
            for i in range(count):
                shutil.copyfile(source,root/folder/(str(i)+'.jpg'))
        self.photos('scan-status')
        rules=self.photos('naming')
        # Simulate an interrupted scan from a prior build which discarded its path list.
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            db.execute("INSERT INTO shared_imports(job,started,label,upload,state,summary) VALUES('old-library',1,'Library',0,'interrupted','{}')")
            db.execute("INSERT INTO shared_import_rules VALUES('old-library',?)",(json.dumps(rules),))
        first=self.photos('scan',{'folder':'Holding'})
        resumed=self.photos('resume-scan',{'id':'old-library'})
        self.assertEqual(resumed['state'],'queued')
        second=self.photos('scan',{'folder':'Import 2','naming':{**rules,'delete_duplicates':True}})
        self.assertEqual(second['state'],'queued')
        self.process.kill()
        self.process.wait(timeout=10)
        self.process.stdout.close()
        self.process=None
        self.start()
        deadline=time.monotonic()+60
        while time.monotonic()<deadline:
            with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
                jobs={key:json.loads(raw) for key,raw in db.execute('SELECT id,status FROM shared_jobs')}
            if len(jobs)==3 and all(not job['active'] for job in jobs.values()):
                break
            time.sleep(.1)
        self.assertEqual([jobs[j]['state'] for j in (first['id'],'old-library',second['id'])],['complete']*3,jobs)
        self.assertEqual(jobs[first['id']]['added'],40)
        self.assertEqual(jobs['old-library']['added'],3)
        self.assertEqual(jobs[second['id']]['duplicates'],2)
        self.assertFalse((root/'Library').exists())
        self.assertFalse((root/'Import 2').exists())

    def test_scan_after_cleanup_and_stop(self):
        root=self.core/'Data'/'Photos'
        drop=root/'Drop'
        drop.mkdir(parents=True)
        jpg=self.base/'generated.jpg'
        subprocess.run(['ffmpeg','-nostdin','-v','error','-f','lavfi','-i','color=blue:s=64x48','-frames:v','1',jpg],check=True)
        for n in range(30):
            shutil.copyfile(jpg,drop/f'photo{n}.jpg')
        movie=self.base/'playback.mp4'
        subprocess.run(['ffmpeg','-nostdin','-v','error','-f','lavfi','-i','color=blue:s=64x48','-t','1','-pix_fmt','yuv420p',movie],check=True)
        file,video=self.upload(movie)
        photo=self.photos('attach',{'file':file,'revision':1,'kind':'video'})['id']
        ticket,cookie=self.ticket(photo)
        self.api('set-app',{'app':'music','enabled':True})
        music=self.api('launch',{'app':'music'})['token']
        def song(action,**args):
            return self.request('POST','/music-api',json.dumps(dict(action=action,**args)),
                {'Content-Type':'application/json'},token=music)
        audio=self.base/'song.wav'
        subprocess.run(['ffmpeg','-nostdin','-v','error','-f','lavfi','-i','sine=frequency=440:duration=4',audio],check=True)
        data=audio.read_bytes()
        job=json.loads(song('upload',begin=dict(name=audio.name,size=len(data),operation=str(uuid.uuid4())))[1])
        self.request('PATCH','/file-api/uploads/'+job['id'],data,
                     {'Content-Type':'application/offset+octet-stream','Upload-Offset':'0'},204)
        recording=self.finish(job)[0]['file']
        song('import',file=recording,revision=1,operation=str(uuid.uuid4()),version=0)
        headers,stream=song('ticket',file=recording,revision=1)
        audio_cookie=headers['set-cookie'].split(';')[0]
        self.photos('start-cleanup')
        scan=self.photos('scan',{'folder':'Drop'})
        self.assertEqual(scan['state'],'queued')
        deadline=time.monotonic()+20
        while time.monotonic()<deadline:
            if self.photos('scan-status')['state']=='running':break
            time.sleep(.02)
        self.assertEqual(self.photos('cleanup-status')['state'],'complete')
        # Exercise foreground browsing and actual byte ranges while the worker runs.
        self.assertEqual(self.photos('scan-status')['state'],'running')
        self.photos('shared')
        self.assertTrue(json.loads(song('browse',section='songs')[1])['items'])
        for source,key,expected in [(ticket['url'],cookie,video),(json.loads(stream)['url'],audio_cookie,data)]:
            _,body=self.request('GET',source,headers={'Cookie':key,'Range':'bytes=13-'},token='',status=206)
            self.assertEqual(body,expected[13:])
        self.assertTrue(self.photos('scan-status')['active'])
        payload=jpg.read_bytes()
        _,reply=self.request('POST','/photos-api/chunks/during.jpg',payload,{
            'X-Hearth-Upload':uuid.uuid4().hex,'X-Hearth-Batch':uuid.uuid4().hex,
            'Upload-Length':str(len(payload)),'Upload-Offset':'0'},202)
        receipt=json.loads(reply)['receipt']
        for _ in range(30):
            if any(i['title']=='Photo upload' and i['state']=='queued' for i in self.api('operations')['items']):break
            time.sleep(.02)
        else:self.fail('No upload waiting behind scan')
        self.api('cancel-operation',{'operation':'scan:'+scan['id']})
        for _ in range(100):
            if not self.photos('scan-status')['active']:break
            time.sleep(.05)
        self.assertEqual(self.photos('scan-status')['state'],'stopped')
        for _ in range(100):
            _,reply=self.request('GET','/photos-api/upload-status/'+receipt,status=(200,202))
            if reply:break
            time.sleep(.1)
        self.assertEqual(json.loads(reply)['added'],1)
        self.stop()
        self.start()
        self.token=self.api('login',{'user':'owner','password':'large file test password'},token='')['token']
        self.assertEqual(self.photos('scan-status')['state'],'stopped')
        activity=self.api('operations')
        self.assertTrue(any('Core started' in j['message'] for j in activity['events']))
        self.assertTrue({'Music import','Exact duplicate cleanup'} <= {j['title'] for j in activity['past']})
        self.assertTrue(list(drop.iterdir()))

    def test_media_views_ranges_previews_and_revocation(self):
        if not shutil.which('ffmpeg'):self.skipTest('ffmpeg required for synthetic preview fixtures')
        jpg=self.base/'pixel.jpg';video=self.base/'clip.mp4'
        for args in [
            ['-f','lavfi','-i','color=c=blue:s=640x480','-frames:v','1',str(jpg)],
            ['-f','lavfi','-i','color=c=red:s=320x240:r=10','-t','1','-c:v','libx264','-pix_fmt','yuv420p',str(video)]]:
            subprocess.run(['ffmpeg','-nostdin','-v','error','-y',*args],check=True,timeout=30)
        source_digests={p:hashlib.sha256(p.read_bytes()).hexdigest() for p in [jpg,video]}
        photo_file,jpeg_bytes=self.upload(jpg)
        video_file,video_bytes=self.upload(video)
        photo=self.photos('attach',{'file':photo_file,'revision':1,'kind':'photo'})['id']
        movie=self.photos('attach',{'file':video_file,'revision':1,'kind':'video'})['id']
        photos_key=self.api('launch',{'app':'photos'})['token']
        ticket,cookie=self.ticket(photo,photos_key)
        movie_ticket,movie_cookie=self.ticket(movie,photos_key)
        self.request('GET',ticket['url'],token='',status=401)
        self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],jpeg_bytes)
        self.request('GET',movie_ticket['url'],headers={'Cookie':cookie},token='',status=401)
        h,body=self.request('HEAD',ticket['url'],headers={'Cookie':cookie},token='')
        self.assertEqual(body,b'');self.assertEqual(int(h['content-length']),len(jpeg_bytes))
        self.assertEqual(h['accept-ranges'],'bytes')
        for media,expected,c in [(ticket,jpeg_bytes,cookie),(movie_ticket,video_bytes,movie_cookie)]:
            headers={'Cookie':c,'Range':'bytes=0-9'}
            h,data=self.request('GET',media['url'],headers=headers,token='',status=206)
            self.assertEqual(data,expected[:10]);self.assertEqual(h['content-range'],f'bytes 0-9/{len(expected)}')
            self.assertEqual(self.request('GET',media['url'],headers={'Cookie':c,'Range':'bytes=-17'},token='',status=206)[1],expected[-17:])
            self.request('GET',media['url'],headers={'Cookie':c,'Range':'bytes=0-1,4-6'},token='',status=416)
            self.request('GET',media['url'],headers={'Cookie':c,'Range':'bytes=999999999-'},token='',status=416)
            self.assertEqual(self.request('GET',media['url'],headers={**headers,'If-Range':h['etag']},token='',status=206)[1],expected[:10])
            self.assertEqual(self.request('GET',media['url'],headers={**headers,'If-Range':'"different"'},token='')[1],expected)
            for field in ['preview','thumbnail']:
                h,data=self.request('GET',media[field],headers={'Cookie':c},token='')
                self.assertEqual(h['content-type'],'image/jpeg');self.assertTrue(data.startswith(b'\xff\xd8'))
                self.assertLess(len(data),8*1024*1024)
                if shutil.which('ffprobe'):
                    probe=subprocess.run(['ffprobe','-v','error','-select_streams','v:0',
                        '-show_entries','stream=width,height','-of','json','-i','pipe:0'],
                        input=data,stdout=subprocess.PIPE,check=True,timeout=10)
                    dimensions=json.loads(probe.stdout)['streams'][0]
                    bound=320 if field=='thumbnail' else 1600
                    self.assertLessEqual(max(dimensions['width'],dimensions['height']),bound)

                self.assertEqual(self.request('GET',media[field],headers={'Cookie':c},token='')[1],data)
        # A planted cache symlink cannot serve unrelated bytes or overwrite its target.
        cache=self.core/'Meta'/'photos-cache'
        victim=self.base/'private-fixture';victim.write_bytes(b'private fixture bytes')
        cached=next(cache.glob(hashlib.sha256(jpeg_bytes).hexdigest()+'-320-v1.jpg'))
        cached.unlink();cached.symlink_to(victim)
        h,data=self.request('GET',ticket['thumbnail'],headers={'Cookie':cookie},token='')
        self.assertTrue(data.startswith(b'\xff\xd8'));self.assertEqual(victim.read_bytes(),b'private fixture bytes')
        cached.unlink()
        # Every Photos reference pins its original version despite generic file updates.
        self.upload(video,target=photo_file,revision=1)
        self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],jpeg_bytes)
        self.api('add-user',{'user':'reader','password':'reader photos test password'})
        reader=self.api('login',{'user':'reader','password':'reader photos test password'})['token']
        self.request('GET',ticket['url'],token=reader,status=(403,404,409))
        self.photos('ticket',{'id':photo},token=reader,status=404)
        self.api('set-app',{'app':'notes','enabled':True})
        notes_key=self.api('launch',{'app':'notes'})['token']
        self.request('GET',ticket['url'],token=notes_key,status=(401,403))
        # A member's own media ticket loses access immediately after Space revocation.
        owner_token=self.token
        self.token=reader
        member_file,_=self.upload(jpg)
        member_photo=self.photos('attach',{'file':member_file,'revision':1,'kind':'photo'})['id']
        member_key=self.api('launch',{'app':'photos'})['token']
        member_ticket,member_cookie=self.ticket(member_photo,member_key)
        self.token=owner_token
        space=self.api('space-directory',{'spaces':{'op':'create','name':'Reviewers'}})['id']
        self.api('space-directory',{'spaces':{'op':'member','space':space,'user':'reader','enabled':True}})
        self.api('app-access',{'app':'photos','space':space})
        # Changing app policy retires old scopes; issue a fresh member scope.
        member_key=self.api('launch',{'app':'photos'},token=reader)['token']
        member_ticket,member_cookie=self.ticket(member_photo,member_key)
        self.request('GET',member_ticket['url'],headers={'Cookie':member_cookie},token='')
        self.api('space-directory',{'spaces':{'op':'member','space':space,'user':'reader','enabled':False}})
        self.request('GET',member_ticket['url'],headers={'Cookie':member_cookie},token='',status=(401,403))
        self.api('app-access',{'app':'photos','space':''})
        photos_key=self.api('launch',{'app':'photos'})['token']
        ticket,cookie=self.ticket(photo,photos_key)
        movie_ticket,movie_cookie=self.ticket(movie,photos_key)
        self.api('set-app',{'app':'files','enabled':False})
        self.assertEqual(self.request('GET',movie_ticket['url'],headers={'Cookie':movie_cookie},token='')[1],video_bytes)
        self.photos('edit',{'id':photo,'caption':'','taken_at':'','trashed':True})
        self.request('GET',ticket['url'],headers={'Cookie':cookie},token='',status=(403,404,409))
        self.photos('ticket',{'id':photo},status=404)
        self.photos('edit',{'id':photo,'caption':'','taken_at':'','trashed':False})
        ticket,cookie=self.ticket(photo,photos_key)
        self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],jpeg_bytes)
        self.api('set-app',{'app':'photos','enabled':False})
        self.request('GET',movie_ticket['url'],headers={'Cookie':movie_cookie},token='',status=(401,403))
        self.api('set-app',{'app':'photos','enabled':True})
        photos_key=self.api('launch',{'app':'photos'})['token']
        ticket,cookie=self.ticket(photo,photos_key)
        self.api('logout')
        self.request('GET',ticket['url'],headers={'Cookie':cookie},token='',status=(401,403))
        for path,digest in source_digests.items():self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(),digest)

    def test_unavailable_original_and_unsupported_preview(self):
        opaque=self.base/'unsupported.bin';opaque.write_bytes(b'not a decodable image')
        file,payload=self.upload(opaque)
        photo=self.photos('attach',{'file':file,'revision':1,'kind':'other'})['id']
        ticket,cookie=self.ticket(photo)
        self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],payload)
        self.request('GET',ticket['preview'],headers={'Cookie':cookie},token='',status=409)
        # Mutate only this disposable server original; stale bytes must not leak through old tickets.
        with sqlite3.connect(self.core/'Meta'/'hearth.sqlite') as db:
            relative=db.execute('SELECT b.path FROM file_versions v JOIN file_blobs b ON b.id=v.blob WHERE v.file=? AND v.number=1',(file,)).fetchone()[0]
        original=self.core/'Data'/relative
        original.write_bytes(b'changed disposable bytes')
        self.request('GET',ticket['url'],headers={'Cookie':cookie},token='',status=409)
        self.request('GET',ticket['thumbnail'],headers={'Cookie':cookie},token='',status=409)

    def test_trash_stops_an_active_stream(self):
        fixture=self.base/'stream.mp4';fixture.write_bytes(bytes(16*1024*1024))
        file,payload=self.upload(fixture)
        photo=self.photos('attach',{'file':file,'revision':1,'kind':'video'})['id']
        ticket,cookie=self.ticket(photo)
        connection=http.client.HTTPConnection(self.host,timeout=15)
        connection.request('GET',ticket['url'],headers={'Host':self.host,'Cookie':cookie})
        response=connection.getresponse();self.assertEqual(response.status,200)
        received=len(response.read(1024))
        self.photos('edit',{'id':photo,'caption':'','taken_at':'','trashed':True})
        try:
            received+=len(response.read())
        except http.client.IncompleteRead as error:
            received+=len(error.partial)
        finally:
            connection.close()
        self.assertLess(received,len(payload),'Trashing must terminate an existing stream')
        self.photos('edit',{'id':photo,'caption':'','taken_at':'','trashed':False})
        ticket,cookie=self.ticket(photo)
        self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],payload)

    def test_albums_preserve_originals_and_reject_stale_order(self):
        originals=[]
        for index in range(2):
            fixture=self.base/f'album-{index}.bin';fixture.write_bytes(f'original {index}'.encode())
            file,payload=self.upload(fixture)
            photo=self.photos('attach',{'file':file,'revision':1,'kind':'other'})['id']
            originals.append((photo,payload))
        one,two=[value[0] for value in originals]
        album=self.photos('create-album',{'title':'Family'})['id']
        self.photos('place',{'album':album,'id':one,'position':10,'caption':'First placement'})
        self.photos('place',{'album':album,'id':two,'position':20,'caption':'Second placement'})
        items=self.photos('album-items',{'album':album})['items']
        self.assertEqual([item['id'] for item in items],[one,two])
        self.assertEqual([item['placement_caption'] for item in items],['First placement','Second placement'])
        self.photos('rename-album',{'album':album,'title':'Renamed'})
        albums=self.photos('albums')['items'];self.assertEqual(albums[0]['title'],'Renamed');self.assertEqual(albums[0]['count'],2)
        self.photos('reorder',{'album':album,'expected':[one,two],'order':[two,one]})
        self.photos('reorder',{'album':album,'expected':[one,two],'order':[one,two]},status=409)
        self.photos('reorder',{'album':album,'expected':[two,one],'order':[one,one]},status=409)
        self.assertEqual([item['id'] for item in self.photos('album-items',{'album':album})['items']],[two,one])
        self.api('add-user',{'user':'reader','password':'reader album test password'})
        reader=self.api('login',{'user':'reader','password':'reader album test password'})['token']
        self.assertEqual(self.photos('albums',token=reader)['items'],[])
        for action,values in [
                ('album-items',{}),('rename-album',{'title':'Stolen'}),('delete-album',{}),
                ('place',{'id':one,'position':0}),('remove-placement',{'id':one}),
                ('reorder',{'expected':[two,one],'order':[one,two]})]:
            self.photos(action,{'album':album,**values},token=reader,status=409)
        self.photos('remove-placement',{'album':album,'id':two})
        self.assertEqual([item['id'] for item in self.photos('album-items',{'album':album})['items']],[one])
        self.photos('delete-album',{'album':album})
        self.assertEqual(self.photos('albums')['items'],[])
        self.assertEqual(len(self.photos('list')['items']),2)
        for photo,payload in originals:
            ticket,cookie=self.ticket(photo)
            self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],payload)

    def test_exif_and_live_relationships_preserve_originals_and_decisions(self):
        if not shutil.which('exiftool'):self.skipTest('exiftool required for EXIF fixtures')
        fixtures=Path(__file__).resolve().parents[1]/'tests'/'fixtures'
        photo_file,still_bytes=self.upload(fixtures/'photos-live.jpg')
        movie_file,movie_bytes=self.upload(fixtures/'photos-live.mov')
        photo=self.photos('attach',{'file':photo_file,'revision':1,'kind':'photo'})['id']
        movie=self.photos('attach',{'file':movie_file,'revision':1,'kind':'video'})['id']
        self.assertEqual(self.photos('metadata',{'id':photo})['status'],'pending')
        for id in [photo,movie]:
            result=self.photos('extract-metadata',{'id':id})
            self.assertEqual(result['status'],'ready',result)
            self.assertEqual(result['metadata']['content_identifier'],'11111111-2222-4333-8444-555555555555')
        extracted=self.photos('metadata',{'id':photo})['metadata']
        self.assertEqual(extracted['width'],80);self.assertEqual(extracted['height'],60)
        motion_metadata=self.photos('metadata',{'id':movie})
        self.assertIsNone(motion_metadata['metadata']['captured_at'])
        self.assertEqual(motion_metadata['inherited_capture']['photo'],photo)
        self.assertIn('2020',extracted['captured_at']);self.assertEqual(extracted['offset'],'-04:00')
        self.assertFalse(any('SourceFile' in k or 'Directory' in k or 'FileModifyDate' in k for k in extracted['tags']))
        links=self.photos('relationships',{'id':photo})['items']
        self.assertTrue(any(v['id']==movie and v['kind']=='live' for v in links),links)
        self.photos('edit',{'id':photo,'caption':'Manual caption','taken_at':'2022-04-05T01:02:03+02:00','trashed':False})
        self.photos('extract-metadata',{'id':photo})
        listed=next(v for v in self.photos('list')['items'] if v['id']==photo)
        self.assertEqual(listed['taken_at'],'2022-04-05T01:02:03+02:00')
        self.assertIn('2020',listed['captured_at'])
        self.photos('unlink',{'id':photo,'related':movie,'kind':'live','role':'motion'})
        self.assertEqual(self.photos('reconcile',{'id':photo})['status'],'excluded')
        self.assertEqual(self.photos('relationships',{'id':photo})['items'],[])
        self.photos('link',{'id':photo,'related':movie,'kind':'live','role':'motion'})
        # A second owner cannot read EXIF, companion names or associate private originals.
        self.api('add-user',{'user':'reader','password':'metadata reader password'})
        reader=self.api('login',{'user':'reader','password':'metadata reader password'})['token']
        for action in ['metadata','extract-metadata','relationships','reconcile']:
            self.photos(action,{'id':photo},token=reader,status=409)
        self.photos('link',{'id':photo,'related':movie,'kind':'live','role':'motion'},token=reader,status=409)
        ticket,cookie=self.ticket(movie)
        self.photos('edit',{'id':photo,'caption':'Manual caption','taken_at':'2022-04-05T01:02:03+02:00','trashed':True})
        self.request('GET',ticket['url'],headers={'Cookie':cookie},token='',status=404)
        self.assertEqual(self.photos('metadata',{'id':photo})['metadata']['captured_at'],extracted['captured_at'])
        self.photos('edit',{'id':photo,'caption':'Manual caption','taken_at':'2022-04-05T01:02:03+02:00','trashed':False})
        for id,payload in [(photo,still_bytes),(movie,movie_bytes)]:
            url,cookie=self.ticket(id)
            self.assertEqual(self.request('GET',url['url'],headers={'Cookie':cookie},token='')[1],payload)
        # Relationships and manual choices survive a service restart.
        self.stop();self.start();self.token=self.api('login',{'user':'owner','password':'large file test password'})['token']
        self.assertTrue(any(v['id']==movie for v in self.photos('relationships',{'id':photo})['items']))

    def test_sidecars_xml_binary_and_shared_companion_trash(self):
        source=Path(__file__).resolve().parents[1]/'tests'/'fixtures'/'photos-live.jpg'
        file,_=self.upload(source)
        photo=self.photos('attach',{'file':file,'revision':1,'kind':'photo'})['id']
        second=self.base/'second.jpg';second.write_bytes(source.read_bytes())
        second_file,_=self.upload(second)
        other=self.photos('attach',{'file':second_file,'revision':1,'kind':'photo'})['id']
        for fmt,name in [(plistlib.FMT_XML,'edit.AAE'),(plistlib.FMT_BINARY,'edit-binary.AAE')]:
            sidecar=self.base/name
            sidecar.write_bytes(plistlib.dumps({'adjustmentFormatIdentifier':'fixture.adjustment','adjustmentFormatVersion':'1','adjustmentEditorBundleID':'fixture.editor','adjustmentData':b'opaque edit bytes'},fmt=fmt))
            sidecar_file,payload=self.upload(sidecar)
            id=self.photos('attach',{'file':sidecar_file,'revision':1,'kind':'other'})['id']
            detail=self.photos('parse-sidecar',{'id':id})
            self.assertEqual(detail['status'],'ready',detail);self.assertEqual(detail['editor'],'fixture.editor')
            self.assertEqual(detail['rendering'],'not-applied');self.assertEqual(detail['adjustment_bytes'],len(b'opaque edit bytes'))
            for parent,role in [(photo,'original'),(other,'edited')]:
                self.photos('link',{'id':parent,'related':id,'kind':'sidecar','role':role})
            self.photos('edit',{'id':photo,'caption':'','taken_at':'','trashed':True})
            url,cookie=self.ticket(id) # Other active parent still needs this original.
            self.assertEqual(self.request('GET',url['url'],headers={'Cookie':cookie},token='')[1],payload)
            self.photos('edit',{'id':other,'caption':'','taken_at':'','trashed':True})
            self.request('GET',url['url'],headers={'Cookie':cookie},token='',status=404)
            self.photos('edit',{'id':other,'caption':'','taken_at':'','trashed':False})
            url,cookie=self.ticket(id)
            self.assertEqual(self.request('GET',url['url'],headers={'Cookie':cookie},token='')[1],payload)
            self.photos('edit',{'id':photo,'caption':'','taken_at':'','trashed':False})
        malformed=self.base/'broken.AAE';malformed.write_bytes(b'not a plist')
        file,payload=self.upload(malformed);id=self.photos('attach',{'file':file,'revision':1,'kind':'other'})['id']
        self.assertEqual(self.photos('parse-sidecar',{'id':id})['status'],'error')
        url,cookie=self.ticket(id)
        self.assertEqual(self.request('GET',url['url'],headers={'Cookie':cookie},token='')[1],payload)

    def test_xmp_opaque_and_bad_sidecars_preserve_original_bytes(self):
        cases=[
            ('settings.xmp',b'<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:CreateDate="2024-01-02T03:04:05Z"/></rdf:RDF></x:xmpmeta>','ready'),
            ('settings.unknown',b'opaque edit instruction bytes','opaque'),
            ('entities.AAE',b'<?xml version="1.0"?><!DOCTYPE plist [<!ENTITY hostile SYSTEM "file:///nonexistent-fixture">]><plist version="1.0"><dict><key>adjustmentFormatIdentifier</key><string>&hostile;</string></dict></plist>','error'),
            ('large.AAE',b' '*(8*1024*1024+1),'error'),
        ]
        for name,payload,state in cases:
            path=self.base/name;path.write_bytes(payload)
            file,_=self.upload(path);id=self.photos('attach',{'file':file,'revision':1,'kind':'other'})['id']
            result=self.photos('parse-sidecar',{'id':id})
            self.assertEqual(result['status'],state,result)
            self.assertEqual(result['rendering'],'not-applied')
            self.assertEqual(self.photos('relationships',{'id':id})['sidecar']['status'],state)
            if name.endswith('.xmp'):
                self.assertIsNone(self.photos('metadata',{'id':id})['metadata']['captured_at'])
            ticket,cookie=self.ticket(id)
            self.assertEqual(self.request('GET',ticket['url'],headers={'Cookie':cookie},token='')[1],payload)

if __name__=='__main__':unittest.main()
