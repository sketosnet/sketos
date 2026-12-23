"""Pure offline Cloudflare simulator. Never sends account requests."""
from pathlib import Path
import importlib.util,tempfile,unittest
spec=importlib.util.spec_from_file_location("setup",Path(__file__).resolve().parents[1]/"src/bin/server/cloudflare.py")
setup=importlib.util.module_from_spec(spec);spec.loader.exec_module(setup)
class Account:
    def __init__(self):
        self.writes=[]; self.rules={}; self.hosts=['other.example.com']; self.records=[]; self.deny=''
    def call(self,path,method='GET',body=None,missing=False):
        if method!='GET':self.writes.append(path)
        if path.startswith('/zones?'):return [{'id':'a'*32,'name':'example.com','account':{'id':'b'*32}}]
        if '/dns_records?' in path:return self.records
        if path.endswith('/dns_records'):self.records.append(body);return body
        if path.endswith('/cfd_tunnel'):
            assert body['config_src']=='local'
            return {'id':'01234567-abcd-0123-aaaa-1234567890ab'}
        if path.endswith('/hostname_associations'):
            if method=='PUT':self.hosts=body['hostnames']
            return {'hostnames':self.hosts.copy()}
        if path.endswith('/entrypoint'):return self.rules.get(path.split('/')[-2])
        if path.endswith('/rulesets'):
            phase=body['phase']
            if self.deny==phase:raise setup.Stop('denied')
            self.rules[phase]={'id':phase,'rules':body['rules']};return self.rules[phase]
        if method=='PATCH':
            rule=self.rules[path.split('/')[-3]]['rules'][0]
            assert path.endswith('/'+rule['id'])
            rule.update(body)
            return rule
        if path.endswith('/rules'):
            body=dict(body);body.pop('position',None)
            self.rules[path.split('/')[-2]]['rules'].append(body);return {}
        raise AssertionError(path)
class Provision(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup)
        self.dir=Path(self.tmp.name);self.a=Account()
    def apply(self):return setup.configure(self.a,self.dir,'hearth.example.com',[''])
    def test_create_preserve_and_repeat(self):
        self.a.rules['http_request_firewall_custom']={'id':'http_request_firewall_custom','rules':[{'ref':'foreign'}]}
        self.assertTrue(self.apply()['ok'])
        self.assertEqual(self.a.hosts,['other.example.com'])
        self.assertTrue(self.a.writes[-1].endswith('/dns_records'))
        self.assertTrue(self.a.records[0]['proxied'])
        self.assertIn({'ref':'foreign'},self.a.rules['http_request_firewall_custom']['rules'])
        self.assertEqual((self.dir/'tunnel.json').stat().st_mode&0o777,0o600)
        self.a.writes=[];self.apply();self.assertFalse(self.a.writes)
        self.a.rules['http_request_firewall_custom']['rules'][-1]['enabled']=False
        with self.assertRaises(setup.Stop):self.apply()
    def test_migration(self):
        self.apply()
        (self.dir/'passkeys-v1').rename(self.dir/'provisioned')
        self.a.hosts.append('hearth.example.com')
        valid='ssl and cf.tls_client_auth.cert_verified and not cf.tls_client_auth.cert_revoked'
        block=self.a.rules['http_request_firewall_custom']['rules'][0]
        block.update(id='firewall',expression=block['expression'].replace('not ssl','not ('+valid+')'))
        transform=self.a.rules['http_request_late_transform']['rules'][0]
        transform.update(id='transform',expression=transform['expression'].replace('and ssl)','and '+valid+')'))
        transform['action_parameters']['headers']['x-hearth-device']=dict(operation='set',expression='cf.tls_client_auth.cert_fingerprint_sha256')
        self.a.writes=[]
        self.apply()
        self.assertEqual(self.a.hosts,['other.example.com'])
        self.assertEqual(len(self.a.writes),3)
        self.assertNotIn('cert_verified',block['expression'])
        self.assertNotIn('x-hearth-device',transform['action_parameters']['headers'])
        self.assertTrue((self.dir/'passkeys-v1').exists())
        self.a.writes=[];self.apply();self.assertFalse(self.a.writes)
    def test_conflict(self):
        self.a.records=[{'type':'A'}]
        with self.assertRaises(setup.Stop):self.apply()
        self.assertFalse(self.a.writes)
    def test_no_publication_on_failure(self):
        self.a.deny='http_request_late_transform'
        with self.assertRaises(setup.Stop):self.apply()
        self.assertFalse(self.a.records)
        self.assertFalse((self.dir/'tunnel.json').exists())
        self.a.deny='';self.apply()
        self.assertEqual(len(self.a.records),1)
if __name__=='__main__':unittest.main()
