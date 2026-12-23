#!/usr/bin/env python3
"""Exercise real HTTP transfers and >4 GiB registration using disposable sparse originals."""
import hashlib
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

BINARY=Path(sys.argv.pop(1) if len(sys.argv)>1 and not sys.argv[1].startswith('-') else 'target/debug/hearth-server').resolve()
CHUNK=4*1024*1024

class LargeFiles(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.base=Path(self.temp.name);self.core=self.base/'core';self.process=None
        self.start(True)
        self.token=self.api('claim',{'name':'File test','user':'owner','password':'large file test password'},token=self.setup)['token']
        self.api('set-app',{'app':'files','enabled':True})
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
        self.assertEqual(code,status,(path,code,data[:600]));return head,data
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
    def test_upload_resume_existing_sparse_file_and_permissions(self):
        payload=b'hearth-file\x00'*(CHUNK//11+100000);sha=hashlib.sha256(payload).hexdigest()
        begin={'operation':'upload-operation-001','name':'example.mp4','size':len(payload),'sha256':sha}
        job=self.files('upload',{'begin':begin});self.assertEqual(job['id'],self.files('upload',{'begin':begin})['id']);path='/file-api/uploads/'+job['id']
        self.request('PATCH',path,payload[:CHUNK],{'Content-Type':'application/offset+octet-stream','Upload-Offset':'0'},204)
        self.request('PATCH',path,b'x',{'Content-Type':'application/offset+octet-stream','Upload-Offset':'0'},409)
        self.request('PATCH',path,b'x'*(CHUNK+1),{'Content-Type':'application/offset+octet-stream','Upload-Offset':str(CHUNK)},413)
        self.stop();self.start();self.token=self.api('login',{'user':'owner','password':'large file test password'})['token']
        headers,_=self.request('HEAD',path,status=204);self.assertEqual(headers['upload-offset'],str(CHUNK))
        self.request('PATCH',path,payload[CHUNK:],{'Content-Type':'application/offset+octet-stream','Upload-Offset':str(CHUNK)},204)
        job,_=self.finish(job);self.assertEqual(job['state'],'complete',job);file=job['file'];content='/file-api/content/'+file
        self.assertEqual(self.request('GET',content)[1],payload)
        h,data=self.request('GET',content,headers={'Range':'bytes=-19'},status=206);self.assertEqual(data,payload[-19:]);self.assertEqual(h['accept-ranges'],'bytes')
        self.request('GET',content,headers={'Range':'bytes=0-1,4-6'},status=416)
        h,_=self.request('GET',content,headers={'Range':'bytes='+str(len(payload))+'-'},status=416);self.assertEqual(h['content-range'],'bytes */'+str(len(payload)))
        h,data=self.request('HEAD',content);self.assertEqual(int(h['content-length']),len(payload));self.assertEqual(data,b'')
        self.request('GET',content,token='',status=401)
        h,ticket=self.request('POST','/file-api/ticket',json.dumps({'file':file}),{'Content-Type':'application/json'});cookie=h['set-cookie'].split(';')[0]
        self.assertNotIn(self.token,json.loads(ticket)['url']);self.assertEqual(self.request('GET',content,headers={'Cookie':cookie,'Range':'bytes=0-5'},token='',status=206)[1],payload[:6])
        # The server reads a >4 GiB sparse original, but never copies or rewrites it.
        nas=self.base/'synology';nas.mkdir();original=nas/'large-video.mp4';length=4*1024**3+17
        with original.open('wb') as f:f.write(b'video header');f.truncate(length);f.seek(length-17);f.write(b'footer-over-4-gib')
        before=original.stat();root=self.files('approve-root',{'path':str(nas),'label':'Synology fixture'})
        self.files('approve-root',{'path':str(self.core),'label':'Private Core'},status=400)
        memory=int(subprocess.check_output(['ps','-o','rss=','-p',str(self.process.pid)],text=True).strip())
        request={'operation':'register-operation-001','name':original.name,'root':root['id'],'path':original.name,'size':length}
        job=self.files('register',{'begin':request});job,peak=self.finish(job);self.assertEqual(job['state'],'complete',job)
        self.assertLess(peak-memory,96*1024,'Verification should not buffer the original')
        after=original.stat();self.assertEqual((before.st_ino,before.st_size,before.st_mtime_ns,before.st_blocks),(after.st_ino,after.st_size,after.st_mtime_ns,after.st_blocks))
        large=job['file'];url='/file-api/content/'+large
        h,data=self.request('GET',url,headers={'Range':'bytes=4294967296-'},status=206);self.assertEqual(data,b'footer-over-4-gib');self.assertEqual(h['content-range'],f'bytes 4294967296-{length-1}/{length}')
        self.assertLess(sum(p.stat().st_size for p in (self.core/'Data').rglob('*') if p.is_file()),len(payload)+4096)
        request['operation']='register-operation-002';again,_=self.finish(self.files('register',{'begin':request}));self.assertEqual(again['file'],large)
        # A consistent SQLite snapshot includes large files, while old bounded bundles fail explicitly.
        snapshot=self.request('GET','/file-api/content/library')[1];self.assertTrue(snapshot.startswith(b'SQLite format 3'))
        target=self.base/'snapshot.sqlite';target.write_bytes(snapshot)
        with sqlite3.connect(target) as db:self.assertEqual(db.execute('select count(*) from file_entries').fetchone()[0],2)
        self.api('bundle',status=400)
        self.api('add-user',{'user':'reader','password':'reader file test password'})
        reader=self.api('login',{'user':'reader','password':'reader file test password'})['token']
        self.request('GET',url,token=reader,status=404)
        self.files('edit',{'file':large,'action':'grant','person':'reader','enabled':True})
        self.assertEqual(self.request('GET',url,headers={'Range':'bytes=-17'},token=reader,status=206)[1],b'footer-over-4-gib')
        self.files('roots',token=reader,status=403)
        self.files('edit',{'file':large,'action':'grant','person':'reader','enabled':False});self.request('GET',url,token=reader,status=404)
        self.files('edit',{'file':large,'action':'rename','name':'Renamed video.mp4'})
        self.assertEqual(self.files('info',{'file':large})['head'],2)
        # Approved markers stop an unavailable/remounted folder being silently replaced.
        marker=next(nas.glob('.hearth-source-*'));marker.rename(nas/'missing-marker');self.request('GET',url,status=409);(nas/'missing-marker').rename(marker)
        # Revoking the parent session also revokes its cookie download ticket.
        connection=http.client.HTTPConnection(self.host,timeout=10);connection.request('GET',url,headers={'Host':self.host,'Authorization':'Bearer '+self.token});stream=connection.getresponse();self.assertEqual(stream.status,200);received=len(stream.read(128*1024))
        self.api('logout')
        while received<32*1024*1024:
            chunk=stream.read(128*1024)
            if not chunk:break
            received+=len(chunk)
        connection.close();self.assertLess(received,32*1024*1024,'Revoked session must stop an already open stream')
        self.request('GET',content,headers={'Cookie':cookie},token='',status=401)

if __name__=='__main__':unittest.main()
