# Embedded after cloudflare.py. Use the official cf client in a disposable home.
import subprocess, tarfile, shutil, io
from urllib.parse import urlsplit, parse_qs

def emit(**data):
    print(json.dumps(data),flush=True)

def runtime(folder):
    arch={'x86_64':'x64','aarch64':'arm64'}.get(platform.machine())
    require(sys.platform=='linux' and arch,'Use manual setup on this platform.')
    node='node-linux-'+arch
    pins={
        node:('22.24.0',{'x64':'vZYPlB3Ivt4JXaj4/JyQy3FOgL8BrEwEoNMhjDA5NgzfkuuoYq3alI41jqdAMjOXbTp1Uc4mLtkU4YJFeVkKIw==','arm64':'+QnrFxw9BR1/ucZqYz0vDhgTJ3twG6NC0w3zzOVRdeJvSGgE09t+FWRzTz2IRL2eNUkYx22WFoA28DKqe9mLHg=='}[arch]),
        'cf':('1.3.0','rY1iTrwsIwTEo2nH1JnOWjlU9+qp1Q/i+7RnfCComYIrRAhuDn4Dbjk8unkejfWyfzfZkVRiy9mWmJyTGhTbfg==')}
    dest=folder/('cf-1.3.0-node-22.24.0-'+arch)
    if not dest.exists():
        with tempfile.TemporaryDirectory(dir=folder) as tmp:
            for pkg,(ver,digest) in pins.items():
                url=f'https://registry.npmjs.org/{pkg}/-/{pkg}-{ver}.tgz'
                with build_opener(ProxyHandler({}),NoRedirect()).open(url,timeout=50) as response:
                    data=response.read(65000000)
                require(hashlib.sha512(data).digest()==base64.b64decode(digest),'Cloudflare helper verification failed.')
                with tarfile.open(fileobj=io.BytesIO(data),mode='r:gz') as archive:
                    for member in archive:
                        if not member.isfile() or not member.name.startswith('package/'):continue
                        rel=Path(member.name[8:])
                        if rel.is_absolute() or '..' in rel.parts:raise ValueError()
                        if pkg==node and str(rel) not in ('bin/node','LICENSE'):continue
                        path=Path(tmp)/pkg/rel
                        path.parent.mkdir(parents=True,exist_ok=True)
                        with path.open('xb') as f:shutil.copyfileobj(archive.extractfile(member),f)
                        if str(rel)=='bin/node':path.chmod(0o700)
            try:os.rename(tmp,dest)
            except OSError:
                if not dest.is_dir():raise
    return [str(dest/node/'bin/node'),str(dest/'cf/bin/cf')]

class Client:
    def __init__(self,cmd,home):
        self.cmd=cmd
        self.home=home
        self.options=dict(cwd=home,env=dict(HOME=home,XDG_CONFIG_HOME=home,XDG_CACHE_HOME=home,TMPDIR=home,
            PATH='/usr/bin:/bin',NO_COLOR='1',CLOUDFLARE_TELEMETRY_DISABLED='1'),stdin=subprocess.DEVNULL)
    def login(self,tunnel,migration=False):
        scopes='zone.read dns.read'
        if not migration:scopes+=' dns.write'
        if tunnel:
            scopes+=' ssl-and-certificates.read ssl-and-certificates.write' if migration else ' argotunnel.write'
            scopes+=' zone-waf.read zone-waf.write zone-transform-rules.read zone-transform-rules.write cache-settings.read cache-settings.write'
        args=['auth','login','--no-browser','--device','--no-use-keyring','--scopes',*scopes.split()]
        with subprocess.Popen(self.cmd+args,**self.options,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True) as p:
            url=None
            for line in p.stdout:
                value=re.sub(r'\x1b\[[0-9;]*m','',line).strip()
                if re.fullmatch(r'https://dash\.cloudflare\.com/[a-zA-Z0-9_./-]+',value):url=value
                elif url and re.fullmatch('[a-zA-Z0-9-]{6,16}',value):
                    emit(phase='approve',url=url,code=value)
                    url=None
            require(p.wait()==0,'Cloudflare sign-in failed or timed out. Try again or use manual setup.')
        emit(phase='applying')
    def run(self,args,body=None,missing=False):
        path=Path(self.home)/'request.json'
        if body is not None:
            path.write_text(json.dumps(body))
            args=args+['--body:file',str(path)]
        try:r=subprocess.run(self.cmd+args,**self.options,capture_output=True,timeout=45)
        finally:
            if path.exists():path.unlink()
        if r.returncode:
            # Only surface numeric metadata. CLI errors can contain credentials.
            raw=r.stderr+b' '+r.stdout
            status=re.search(rb'"(?:status|statusCode|httpStatus)"\s*:\s*([1-5][0-9]{2})\b',raw)
            http=status[1].decode() if status else ''
            if missing and http=='404':return None
            code=re.search(rb'"code"\s*:\s*([0-9]{1,8})\b',raw)
            details=', '.join(filter(None,['HTTP '+http if http else '', 'code '+code[1].decode() if code else '']))
            if args[0]=='ssl':
                operation='Reading' if args[3]=='get' else 'Updating'
                reason=operation+' client certificate hosts failed'
                hint='Check SSL/TLS → Client Certificates → Hosts and SSL and Certificates permissions.'
            else:
                reason='Cloudflare '+args[0]+' request failed'
                hint='Check account permissions and plan limits.'
            raise Stop(reason+(' ('+details+')' if details else '')+'. '+hint)
        if not r.stdout.strip() and args[:4]==['ssl','certificate-authorities','hostname-associations','update']:
            return None # always verified with a separate GET
        value=json.loads(r.stdout)
        if isinstance(value,dict):
            require(value.get('success') is not False and not value.get('errors'),'Cloudflare declined the request.')
            return value.get('result',value)
        return value
    def call(self,path,method='GET',body=None,missing=False):
        u=urlsplit(path)
        parts=u.path.strip('/').split('/')
        name=parse_qs(u.query).get('name',[''])[0]
        if parts==['zones']:return self.run(['zones','list','--name',name,'--status','active'])
        if parts[0]=='accounts':
            self.options['env']['CLOUDFLARE_ACCOUNT_ID']=parts[1]
            return self.run(['tunnels','create'],body)
        zone=['--zone',parts[1]]
        if parts[2]=='dns_records':
            args=['dns','records']+(['list','--name',name] if method=='GET' else ['create'])
        elif parts[2]=='certificate_authorities':
            args=['ssl','certificate-authorities','hostname-associations','get' if method=='GET' else 'update']
        elif parts[2]=='rulesets':
            if method=='GET':args=['rulesets','entrypoint','get',parts[4]]
            elif method=='PATCH':args=['rulesets','rules','update',parts[5],'--ruleset-id',parts[3]]
            elif len(parts)==3:args=['rulesets','create']
            else:args=['rulesets','rules','create',parts[3]]
        else:raise ValueError()
        return self.run(args+zone,body,missing)

def private_dns(api,name,ip):
    zone=name.split('.',1)[1]
    zones=api.call('/zones?'+urlencode({'name':zone}))
    require(len(zones)==1 and zones[0]['name']==zone,'Choose a first-level name in an active Cloudflare zone.')
    z=zones[0]['id']
    root='/zones/'+z+'/dns_records'
    def add(kind,host,value):
        rows=api.call(root+'?'+urlencode({'name':host}))
        if kind=='A' and rows:
            require(len(rows)==1 and rows[0]['type']=='A' and rows[0]['content']==ip and rows[0]['proxied']==False,'This name is in use. Choose another private hostname.')
            return
        require(all(r['type']=='TXT' for r in rows),'Conflicting DNS record. Check the challenge name.')
        return api.call(root,'POST',dict(type=kind,name=host,content=value,ttl=60,proxied=False))['id']
    add('A',name,ip)
    emit(phase='address-written')
    txt=sys.stdin.readline().strip()
    if not txt:return
    host='_acme-challenge.'+name
    record=add('TXT',host,txt)
    try:
        emit(phase='txt-written')
        sys.stdin.readline()
    finally:
        rows=api.call(root+'?'+urlencode({'name':host}))
        if any(r['id']==record and r['type']=='TXT' and r['content'].strip('"')==txt for r in rows):
            api.run(['dns','records','delete',record,'--zone',z,'--force'])

class Progress(list):
    stages=['Installing the connector','Checking the active zone','Checking http_request_firewall_custom',
            'Checking public sign-in settings','Checking http_request_late_transform',
            'Checking http_request_cache_settings','Creating the dedicated tunnel','Creating the proxied DNS record']
    def __setitem__(self,index,value):
        super().__setitem__(index,value)
        if value in self.stages:emit(phase='applying',stage=self.stages.index(value))
    def failed(self,message):
        emit(phase='failed',message=message,stage=self.stages.index(self[0]) if self[0] in self.stages else None)

def device_main():
    progress=Progress(['Preparing the Cloudflare helper'])
    try:
        signal.alarm(720)
        os.umask(0o077)
        data=json.loads(sys.stdin.readline())
        folder=Path(data['directory']).resolve()
        tunnel='ip' not in data
        migration=tunnel and (folder/'provisioned').is_file() and not (folder/'passkeys-v1').exists()
        cmd=runtime(folder)
        with tempfile.TemporaryDirectory(prefix='hearth-cf-') as home:
            api=Client(cmd,home)
            progress[0]='Signing in to Cloudflare'
            try:
                api.login(tunnel,migration)
                if tunnel:
                    progress[0]='Installing the connector'
                    install(folder)
                    configure(api,folder,data['hostname'],progress)
                else:
                    progress[0]='Creating the private DNS records'
                    private_dns(api,data['hostname'],data['ip'])
            finally:
                subprocess.run(cmd+['auth','logout'],**api.options,capture_output=True,timeout=25)
        emit(phase='complete')
    except Stop as e:progress.failed(str(e))
    except Exception:progress.failed(progress[0]+' failed. Check permissions and existing records before retrying.')
if __name__=='__main__':device_main()
