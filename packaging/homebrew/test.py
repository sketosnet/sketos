"""Use a disposable home and foreground process. No login items or real households."""
from pathlib import Path
import json, os, secrets, subprocess, sys, tempfile, time, urllib.request

client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
with tempfile.TemporaryDirectory() as td:
    home = Path(td)
    base = home / 'Library/Application Support/Sketos Homebrew'
    core = base / 'core'
    lib = home / 'libexec'
    lib.mkdir()
    (lib / 'hearth-server').symlink_to(Path(sys.argv[1]).resolve())
    (lib / 'storage-contract').write_text('fixture')
    cmd = home / 'sketos'
    cmd.write_text(Path('packaging/homebrew/sketos').read_text().replace('port=8790','port=18790').replace('@LIBEXEC@', str(lib)).replace('/usr/bin/open', '/usr/bin/true'))
    cmd.chmod(0o755)
    # Simulate brew services and open, retaining real startup and PID checks.
    (home / 'brew').write_text('#!/bin/bash\nexit 42\n')
    (home / 'brew').chmod(0o755)
    env = dict(os.environ, HOME=td, PATH=td+':'+os.environ['PATH'])
    def run(*args):
        return subprocess.run([cmd,*args],env=env,capture_output=True,timeout=20)
    assert run('serve').returncode and not base.exists()
    assert run('setup').returncode == 42
    instance = (core/'instance').read_bytes()
    assert run('setup').returncode == 42 and (core/'instance').read_bytes() == instance
    login = dict(user='owner',password=secrets.token_hex(18))
    for first in (True,False):
        child = subprocess.Popen([cmd,'serve'],env=env)
        try:
            for _ in range(100):
                if (core/'setup-link').exists() or (not first and (base/'service.pid').read_text().strip()==str(child.pid)):
                    time.sleep(0.4)
                    break
                time.sleep(0.1)
            assert child.poll() is None
            assert b'Port 18790 is in use' in run('serve').stderr
            assert (base/'service.pid').read_text().strip() == str(child.pid)
            assert run('setup').returncode == 0
            url='http://127.0.0.1:18790/'
            def api(action,params,token):
                req=urllib.request.Request(url+'api/'+action,json.dumps(params).encode(),{'Origin':url[:-1],'Authorization':'Bearer '+token,'Content-Type':'application/json'})
                return json.load(client.open(req,timeout=10))
            if first:
                setup=(core/'setup-link').read_text().strip()
                assert setup.startswith(url+'#') and len(setup.split('#')[1])==43
                session=api('claim',dict(login,name='Test'),setup.split('#')[1])
            else:
                session=api('login',login,'')
            state=api('status',{},session['token'])
            assert state['release']['channel']=='Homebrew' and not state['remote']['available']
            assert not (core/'setup-link').exists()
        finally:
            child.terminate()
            child.wait(timeout=15)
    legacy = base.with_name('Hearth Homebrew')
    base.rename(legacy)
    (lib/'legacy-storage-contract').write_text('fixture')
    (lib/'storage-contract').write_text('new')
    assert run('setup').returncode == 42 and not base.exists()
    base.mkdir()
    assert b'Two households' in run('setup').stderr
    base.rmdir()
    core = legacy / 'core'
    (lib/'legacy-storage-contract').write_text('other')
    assert run('serve').returncode != 0 and run('setup').returncode != 0
    assert (core/'instance').read_bytes()==instance
    print('Verified Homebrew setup, private claim, restart, login and storage refusal')
