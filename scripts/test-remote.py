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
