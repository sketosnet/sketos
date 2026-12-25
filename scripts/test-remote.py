"""Loopback integration tests. Only a mock connector and disposable credentials."""
import importlib.util
import os, time, json, sys, http.client, re
from pathlib import Path
import unittest
from unittest.mock import patch
spec=importlib.util.spec_from_file_location("fixture",Path(__file__).with_name("test-large-files.py"))
fixture=importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixture)
PASSWORD='large file test password'
DOMAIN='library.example.com'
FP='ef'*32
class Remote(fixture.LargeFiles):
    test_upload_resume_existing_sparse_file_and_permissions=None
    def setup_connector(self):
        self.stop()
        self.folder=self.base/'private'
        self.folder.mkdir(mode=0o700)
        self.fake=self.base/'connector'
        self.fake.write_text('#!/bin/sh\n/bin/cp "$4" "'+str(self.folder/'observed')+'"\nexec /bin/sleep 125\n')
        self.fake.chmod(0o700)
        (self.folder/'edge.key').write_text('a'*64)
        (self.folder/'tunnel.json').write_text(json.dumps({'TunnelID':'12345678-1234-1234-1234-123456789abc'}))
        for file in ['edge.key','tunnel.json']:(self.folder/file).chmod(0o600)
        self.env={'HEARTH_REMOTE_DIR':str(self.folder),'HEARTH_CLOUDFLARED':str(self.fake)}
        with patch.dict(os.environ,self.env):self.start()
        self.token=self.api('login',{'user':'owner','password':PASSWORD},token='')['token']
    def change(self,operation,hostname='',name='',**kwargs):
        return self.api('remote',{'operation':operation,'hostname':hostname,'name':name,'current_password':PASSWORD},**kwargs)
    def test_guest_album_through_connector(self):
        self.setup_connector()
        self.api("set-app",{"app":"photos","enabled":True})
        album=self.api("create-album",{"title":"Holiday photos"},prefix="photos-api")["id"]
        def create(kind):
            links=self.api("guest-create",dict(album=album,kind=kind),prefix="photos-api")
            return links["albums"][0][kind]["url"].split("#")
        _,private=create("upload")
        self.change("configure",DOMAIN)
        self.change("start")
        for _ in range(100):
            if (self.folder/"observed").exists():break
            time.sleep(.03)
        addr=re.search(r"http://(127[.]0[.]0[.]1:[0-9]+)",(self.folder/"observed").read_text())[1]
        def send(path,key,body=b"",status=200,edge="a"*64,extra=None):
            con=http.client.HTTPConnection(addr,timeout=15)
            headers={"Host":DOMAIN,"Origin":"https://"+DOMAIN,"X-Hearth-Edge":edge,"X-Sketos-Album":key}
            headers.update(extra or {})
            con.request("POST",path,body,headers)
            response=con.getresponse()
            data=response.read()
            con.close()
            self.assertEqual(response.status,status,path)
            self.assertIsNone(response.getheader("Set-Cookie"))
            if status==200:self.assertEqual(response.getheader("Cache-Control"),"no-store")
            return data
        send("/guest-api/info",private,status=403)
        url,upload=create("upload")
        self.assertEqual(url,"https://"+DOMAIN+"/guest")
        send("/guest-api/info",upload,status=403,edge="b"*64)
        self.assertEqual(json.loads(send("/guest-api/info",upload))["kind"],"upload")
        image=(Path(__file__).parents[1]/"tests/fixtures/photos-live.jpg").read_bytes()
        send("/guest-api/upload",upload,image)
        # A proxied guest can send separate requests and poll without a cookie.
        part=8*1024**2
        transfer={"X-Sketos-Upload":"cd"*16}
        first={**transfer,"Upload-Offset":"0","Upload-Length":str(part+1)}
        last={**first,"Upload-Offset":str(part)}
        chunk="/guest-api/chunk"
        poll="/guest-api/upload-status"
        send(chunk,private,b"x",403,extra=last)
        ack=send(chunk,upload,image.ljust(part,b"\0"),extra=first)
        self.assertEqual(json.loads(ack),{"offset":part})
        send(chunk,upload,b"\0",403,edge="b"*64,extra=last)
        self.assertEqual(json.loads(send(chunk,upload,b"\0",extra=last)),{"processing":True})
        send(poll,upload,status=403,edge="b"*64,extra=transfer)
        deadline=time.monotonic()+60
        while time.monotonic()<deadline:
            result=json.loads(send(poll,upload,extra=transfer))
            if result=={"ok":True}:break
            self.assertEqual(result,{"processing":True})
            time.sleep(.1)
        else:self.fail("Guest upload through the connector timed out")
        _,view=create("view")
        send(poll,view,status=403,extra=transfer)
        photos=json.loads(send("/guest-api/info",view))["photos"]
        self.assertEqual(len(photos),2)
        for photo in photos:
            self.assertTrue(send("/guest-api/preview/"+photo,view).startswith(b"\xff\xd8"))
        send("/api/login",upload,json.dumps(dict(user="owner",password=PASSWORD)).encode(),403)
        send("/admin/remote-access",view,status=403)
        self.change("stop")
        send(poll,upload,status=403,extra=transfer)
        send("/guest-api/info",view,status=403)
    def test_connector(self):
        self.assertFalse(self.api('status')['remote']['available'])
        self.setup_connector()
        self.api('add-user',{'user':'reader','password':'reader file test password'})
        member=self.api('login',{'user':'reader','password':'reader file test password'},token='')['token']
        self.change('configure',DOMAIN,token=member,status=403)
        self.api('remote',{'operation':'configure','hostname':DOMAIN},status=403)
        self.change('start',status=400)
        for bad in ['localhost','../bad','*.example.com','https://example.com','ok.test.com\ningress:','127.0.0.1']:
            self.change('configure',bad,status=400)
        self.change('configure',DOMAIN)
        self.change('trust',FP,'Kitchen',status=400)
        self.assertTrue(self.change('start')['running'])
        for _ in range(100):
            if (self.folder/'observed').exists():break
            time.sleep(.03)
        config=(self.folder/'observed').read_text()
        self.assertIn('http_status:404',config)
        if os.getenv("TEST_CLOUDFLARED"):
            import subprocess
            command=[os.environ["TEST_CLOUDFLARED"],"tunnel","--no-autoupdate","--config",str(self.folder/"observed"),"ingress"]
            subprocess.run(command+["validate"],check=True)
            subprocess.run(command+["rule","https://"+DOMAIN+"/"],check=True)
        addr=re.search(r'http://(127.0.0.1:\d+)',config)[1]
        def call(path='/',expect=403,payload=None,**extra):
            con=http.client.HTTPConnection(addr,timeout=4)
            headers={'Host':DOMAIN,'Origin':'https://'+DOMAIN,'X-Hearth-Edge':'a'*64,**extra}
            con.request('POST' if payload is not None else 'GET',path,json.dumps(payload) if payload is not None else None,
                        {k:v for k,v in headers.items() if v is not None})
            resp=con.getresponse()
            body=resp.read()
            self.assertEqual(resp.status,expect,(path,body[:70]))
            con.close()
            return resp,body
        call(expect=200,Origin=None)
        call(**{'X-Hearth-Edge':None})
        call(**{'X-Hearth-Edge':'c'*64})
        call(**{'X-Hearth-Device':FP})
        call(Host='other.example.com')
        call(Origin='https://other.example.com')
        call('/admin')
        call('/file-api/content/library',Authorization='Bearer '+self.token)
        call('/api/setup',payload={})
        call('/api/remote',payload={},Authorization='Bearer '+self.token)
        call('/api/login',payload={'user':'owner','password':PASSWORD})
        login={'user':'reader','password':'reader file test password'}
        call('/api/login',payload=login,Origin=None)
        call('/api/login',payload=login)
        call('/api/status',payload={},Authorization='Bearer '+member)
        call('/api/browser-session',401,{},Cookie='__Host-hearth-browser='+member)
        call('/api/passkey-password',payload={})
        call('/api/passkey-register',payload={})
        call('/api/passkey-invite',payload={})
        call('/api/change-password',payload={})
        call('/api/account-mode',payload={})
        self.assertTrue(json.loads(call('/auth-mode',200)[1])['passkeyOnly'])
        self.assertEqual(json.loads(call('/.well-known/webauthn',200,Origin=None)[1]),{'origins':[]})
        self.assertFalse(self.change('stop')['running'])
        call()
        self.stop()
        with patch.dict(os.environ,self.env):self.start()
        self.token=self.api('login',{'user':'owner','password':PASSWORD},token='')['token']
        self.assertFalse(self.api('status')['remote']['enabled'])
if __name__=='__main__': unittest.main()
