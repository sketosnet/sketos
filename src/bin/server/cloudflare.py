"""One-shot owner-authorized provisioning. Input travels over stdin, never argv."""
import base64, hashlib, json, os, platform, re, secrets, signal, sys, tempfile
from pathlib import Path
from urllib.parse import urlencode
from urllib.request import Request, build_opener, HTTPRedirectHandler, ProxyHandler
from urllib.error import HTTPError

class Stop(Exception): pass
class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self,*args): return None

def require(ok,message):
    if not ok: raise Stop(message)

def put_file(path,data,mode=0o600):
    with tempfile.NamedTemporaryFile(dir=path.parent,delete=False) as f:
        f.write(data); f.flush(); os.fsync(f.fileno()); os.fchmod(f.fileno(),mode)
    try: os.link(f.name,path)
    finally: os.unlink(f.name)

def install(folder):
    if os.environ.get('HEARTH_CLOUDFLARED') or Path('/usr/bin/cloudflared').is_file():return
    dest=folder/'cloudflared'
    digests={'x86_64':('amd64','758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2'),
             'aarch64':('arm64','4dcab96c353485a9b7f3919c2762f2875560553469460c821a696b6f16e2d947')}
    require(sys.platform=='linux' and platform.machine() in digests,'Install cloudflared on this server first.')
    arch,digest=digests[platform.machine()]
    if dest.exists(): data=dest.read_bytes()
    else:
        url='https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-linux-'+arch
        with build_opener(ProxyHandler({})).open(url,timeout=35) as response:data=response.read(90_000_000)
    require(hashlib.sha256(data).hexdigest()==digest,'Connector verification failed. Install the official cloudflared binary.')
    if not dest.exists():put_file(dest,data,0o700)

class API:
    def __init__(self,params):
        self.client=build_opener(ProxyHandler({}),NoRedirect())
        req=Request('https://dash.cloudflare.com/oauth2/token',urlencode(dict(grant_type='authorization_code',
            client_id=params['client'],code=params['code'],redirect_uri=params['redirect'],code_verifier=params['verifier'])).encode())
        with self.client.open(req,timeout=15) as response:self.token=json.load(response)['access_token']
    def call(self,path,method='GET',body=None,missing=False):
        req=Request('https://api.cloudflare.com/client/v4'+path,None if body is None else json.dumps(body).encode(),
            {'Authorization':'Bearer '+self.token,'Content-Type':'application/json'},method=method)
        try:
            with self.client.open(req,timeout=15) as response:reply=json.load(response)
        except HTTPError as e:
            if missing and e.code==404:return None
            raise
        require(reply.get('success') is True,'Cloudflare declined the request.')
        return reply['result']

def configure(api,folder,host,progress):
    zone=host.split('.',1)[1]
    progress[0]='Checking the active zone'
    zones=api.call('/zones?'+urlencode({'name':zone,'status':'active'}))
    require(len(zones)==1 and zones[0]['name']==zone,'Select the account for this active zone and a first-level subdomain.')
    z=zones[0]['id'];account=zones[0]['account']['id']
    require(all(re.fullmatch('[a-f0-9]{32}',i) for i in (account,z)),'Invalid account or zone.')
    root='/zones/'+z
    dns=root+'/dns_records'
    own=folder/'provision.json'
    old=json.loads(own.read_text()) if own.exists() else {}
    require(not old or old==dict(zone=z,host=host),'Existing connector belongs to another hostname or zone.')
    cred=folder/'tunnel.json'
    require(old or not (cred.exists() or (folder/'edge.key').exists()),'Manual credentials already exist. Keep the manual configuration.')
    tunnel=json.loads(cred.read_text()) if cred.exists() else {}
    existing=api.call(dns+'?'+urlencode({'name':host}))
    target=tunnel.get('TunnelID','')+'.cfargotunnel.com'
    require(not existing or (len(existing)==1 and tunnel and existing[0]['type']=='CNAME' and existing[0]['content']==target and existing[0]['proxied']),'DNS already exists. Sketos will not replace it.')
    migration=(folder/'provisioned').is_file() and not (folder/'passkeys-v1').exists()
    if migration:
        require(old and existing and tunnel.get('AccountTag')==account and (folder/'edge.key').is_file(),'Check the existing Sketos hostname and connector before updating rules.')
    if not own.exists():put_file(own,json.dumps(dict(zone=z,host=host)).encode())
    if not (folder/'edge.key').exists():put_file(folder/'edge.key',secrets.token_hex(32).encode())
    gate=(folder/'edge.key').read_text().strip()
    require(re.fullmatch('[0-9a-f]{64}',gate),'Check the connector edge key.')
    match='http.host eq "'+host+'"'
    legacy='ssl and cf.tls_client_auth.cert_verified and not cf.tls_client_auth.cert_revoked'
    spoof=' or '.join('any(http.request.headers["x-hearth-'+k+'"][*] ne "")' for k in ('device','edge'))
    def rule(phase,action,expr,params=None,prior=None):
        progress[0]='Checking '+phase
        url=root+'/rulesets'
        entry=api.call(url+'/phases/'+phase+'/entrypoint',missing=True)
        ref='hearth_'+hashlib.sha256((host+phase).encode()).hexdigest()[:24]
        expected=dict(ref=ref,description='Sketos '+host,expression=expr,action=action,enabled=True)
        if params:expected['action_parameters']=params
        def matches(row):return all(row.get(k)==v for k,v in expected.items())
        if entry:
            rows=entry.get('rules',[])
            found=[r for r in rows if r.get('ref')==ref]
            if found:
                require(len(found)==1,'Duplicate Sketos rule. Review it in Cloudflare.')
                row=found[0]
                # Keep the exact legacy description for already provisioned rules.
                if row.get('description') == 'Hearth '+host:
                    expected['description']=row['description']
                if matches(row):return
                previous={**expected,**(prior or {})}
                require(migration and prior and row.get('id') and all(row.get(k)==v for k,v in previous.items()),
                        'Sketos rule differs. Review it in Cloudflare before retrying.')
                api.call(url+'/'+entry['id']+'/rules/'+row['id'],'PATCH',expected)
            else:
                if action=='block':expected['position']={'index':1}
                api.call(url+'/'+entry['id']+'/rules','POST',expected)
                expected.pop('position',None)
        else:
            api.call(url,'POST',dict(name='Sketos '+phase,kind='zone',phase=phase,rules=[expected]))
        updated=api.call(url+'/phases/'+phase+'/entrypoint')
        require(any(matches(r) for r in updated['rules']),'Cloudflare did not confirm the expected rule.')
    rule('http_request_firewall_custom','block','('+match+' and (not ssl or '+spoof+'))',
         prior=dict(expression='('+match+' and (not ('+legacy+') or '+spoof+'))'))
    progress[0]='Checking public sign-in settings'
    assoc=root+'/certificate_authorities/hostname_associations'
    def associations():
        response=api.call(assoc)
        # Cloudflare makes hostnames optional. Never turn a failed GET or an
        # unfamiliar response into an empty replacement list.
        require(isinstance(response,dict) and ('hostnames' in response or not response),
                'Could not read the existing client certificate hosts. Check SSL/TLS → Client Certificates → Hosts.')
        hosts=response.get('hostnames')
        if hosts is None:return []
        require(isinstance(hosts,list) and all(isinstance(n,str) and n for n in hosts),
                'Cloudflare returned an invalid client certificate host list. Check Hosts before retrying.')
        return hosts
    if migration:
        hosts=associations()
        if host in hosts:
            remaining=[h for h in hosts if h!=host]
            require(set(associations())==set(hosts),'Client certificate hosts changed. Please retry.')
            api.call(assoc,'PUT',{'hostnames':remaining})
            require(set(associations())==set(remaining),'Check Client Certificates → Hosts before retrying.')
    edge={'operation':'set','value':gate}
    rule('http_request_late_transform','rewrite','('+match+' and ssl)',{'headers':{'x-hearth-edge':edge}},
         prior=dict(expression='('+match+' and '+legacy+')',action_parameters={'headers':{
            'x-hearth-device':{'operation':'set','expression':'cf.tls_client_auth.cert_fingerprint_sha256'},
            'x-hearth-edge':edge}}))
    rule('http_request_cache_settings','set_cache_settings','('+match+')',{'cache':False})
    progress[0]='Creating the dedicated tunnel'
    if not tunnel:
        secret=base64.b64encode(secrets.token_bytes(32)).decode()
        t=api.call('/accounts/'+account+'/cfd_tunnel','POST',dict(name='hearth-'+secrets.token_hex(8),config_src='local',tunnel_secret=secret))
        require(re.fullmatch(r'[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}',t['id']) and t.get('config_src','local')=='local','Check the new tunnel in Cloudflare.')
        tunnel=dict(AccountTag=account,TunnelSecret=secret,TunnelID=t['id'])
        put_file(cred,json.dumps(tunnel).encode())
    require(tunnel['AccountTag']==account,'Tunnel account mismatch.')
    progress[0]='Creating the proxied DNS record'
    if not existing:
        require(not api.call(dns+'?'+urlencode({'name':host})),'DNS changed during setup. Review it before retrying.')
        api.call(dns,'POST',dict(type='CNAME',name=host,content=tunnel['TunnelID']+'.cfargotunnel.com',proxied=True,ttl=1))
    if not (folder/'passkeys-v1').exists():put_file(folder/'passkeys-v1',b'1')
    return {'ok':True}

def main():
    progress=['Exchanging Cloudflare authorization']
    try:
        signal.alarm(150)
        data=json.load(sys.stdin)
        api=API(data)
        folder=Path(data['directory'])
        progress[0]='Verifying the cloudflared installation'
        install(folder)
        return configure(api,folder,data['hostname'],progress)
    except Stop as e:return {'ok':False,'message':str(e)}
    except HTTPError as e:return {'ok':False,'message':progress[0]+' failed (HTTP '+str(e.code)+'). Review permissions, conflicts and plan limits.'}
    except Exception:return {'ok':False,'message':progress[0]+' failed. Check connectivity and server permissions.'}
