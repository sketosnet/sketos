"""Exercise the Cloudflare helper without a network connection."""
import io,unittest,contextlib
from pathlib import Path
from unittest.mock import patch
lib=Path(__file__).resolve().parents[1]/'src/bin/server'
scope={'__name__':'fixture'}
for name in ['cloudflare','device']:
    exec((lib/(name+'.py')).read_text(),scope)

class DNS(unittest.TestCase):
    def setUp(self):
        self.records={}
        self.deletes=[]
    def call(self,path,method='GET',body=None):
        if path.startswith('/zones?'):return [{'name':'example.org','id':'a'*32}]
        if method=='GET':return self.records.get(path.split('name=')[1],[])
        body['id']='record-'+body['type']
        self.records.setdefault(body['name'],[]).append(body)
        return body
    def run_dns(self):
        with patch('sys.stdin',io.StringIO('challenge\n')),contextlib.redirect_stdout(io.StringIO()):
            scope['private_dns'](self,'setup.example.org','192.168.1.2')
    def test_conflict(self):
        self.records['setup.example.org']=[dict(type='CNAME')]
        with self.assertRaises(scope['Stop']):self.run_dns()
        self.assertFalse(self.deletes)
    def test_cleanup(self):
        self.run=lambda args:self.deletes.append(args[3])
        self.records['_acme-challenge.setup.example.org']=[dict(type='TXT',content='other',id='preserve')]
        self.run_dns()
        self.assertEqual(self.deletes,['record-TXT'])
        self.assertFalse(self.records['setup.example.org'][0]['proxied'])
    def test_error_metadata(self):
        import subprocess,tempfile
        with tempfile.TemporaryDirectory() as home:
            client=scope['Client'](['cf'],home)
            error=subprocess.CompletedProcess([],1,b'',b'{"error":{"message":"private","status":403,"errors":[{"code":10000}]}}')
            with patch('subprocess.run',return_value=error),self.assertRaises(scope['Stop']) as ctx:
                client.call('/zones/'+'a'*32+'/certificate_authorities/hostname_associations')
            self.assertIn('Reading client certificate hosts failed (HTTP 403, code 10000)',str(ctx.exception))
            self.assertNotIn('private',str(ctx.exception))
    def test_approval(self):
        import sys,tempfile
        with tempfile.TemporaryDirectory() as home:
            client=scope['Client']([sys.executable,'-c','print("https://dash.cloudflare.com/oauth2/device\\nabCDxy4B")'],home)
            out=io.StringIO()
            with contextlib.redirect_stdout(out):client.login(True)
            self.assertIn('abCDxy4B',out.getvalue())
            self.assertIn('applying',out.getvalue())
if __name__=='__main__':unittest.main()
