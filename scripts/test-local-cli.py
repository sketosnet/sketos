import http.client,json,os,subprocess,tempfile,time
from pathlib import Path
with tempfile.TemporaryDirectory(prefix='hearth-cli-') as temp:
    core=Path(temp)/'core';sock=Path(temp)/'control.sock';binary=Path('target/debug/hearth-server').resolve()
    server=subprocess.Popen([str(binary),'--init','--data',str(core),'--port','0','--control-socket',str(sock)],stdout=subprocess.PIPE,text=True)
    try:
        server.stdout.readline();url=server.stdout.readline().strip();host=url.removeprefix('http://').rstrip('/')
        def api(action,body,token=''):
            conn=http.client.HTTPConnection(host,timeout=20)
            conn.request('POST','/api/'+action,json.dumps(body),{'Content-Type':'application/json','Authorization':'Bearer '+token})
            resp=conn.getresponse();data=resp.read();conn.close();assert resp.status==200,(action,resp.status,data)
            return json.loads(data)
        claim=(core/'setup-link').read_text().strip().split('#')[1]
        token=api('claim',{'name':'CLI fixture','user':'owner','password':'cli fixture password'},claim)['token']
        for app in ('files','photos'):api('set-app',{'app':app,'enabled':True},token)
        def cli(*args,expected=0):
            cmd=[str(binary),'--cli','--socket',str(sock),*args]
            result=subprocess.run(cmd,text=True,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=35)
            assert result.returncode==expected,(cmd,result.returncode,result.stdout,result.stderr)
            return json.loads(result.stdout) if expected==0 else result.stderr
        first=core/'Data'/'Photos'/'First';second=first.parent/'Second'
        for d in (first,second):d.mkdir(parents=True)
        payload=Path('tests/fixtures/photos-live.jpg').read_bytes()
        for d in (first,second):(d/'Picture.jpg').write_bytes(payload)
        assert 'Path must be inside' in cli('photos','--scan',str(core/'Data'),expected=1)
        assert cli('photos','--file',str(first/'Picture.jpg'))['items'][0]['registered']==False
        assert 'expected server account' in cli('--server-uid',str(os.getuid()+1),'activity',expected=1)
        jobs=cli('photos','--scan',str(first),'Second')['jobs']
        assert len(jobs)==2 and {j['folder'] for j in jobs}=={'First','Second'}
        ids={j['id'] for j in jobs}
        for i in range(100):
            history=cli('photos','--history')['items']
            done={j['id'] for j in history if j['state']=='complete' and j['summary'].get('added')==1}
            if ids<=done:break
            time.sleep(.1)
        assert ids<=done,history
        assert not first.exists() and not second.exists()
        assert isinstance(cli('activity')['items'],list)
        assert isinstance(cli('logs'),dict)
        assert cli('photos','--failures',jobs[0]['id'])['paths']==[]
        for d,_,files in os.walk(core/'Data'/'Photos'):
            for name in files:
                if name.endswith('.jpg'):
                    assert cli('photos','--file',str(Path(d)/name))['items'][0]['registered']
        print('CLI peer-identity check, absolute-path validation, multiple durable scan jobs, Activity/history/logs, file status, and empty-folder removal verified')
    finally:
        server.terminate();server.wait(timeout=10)
