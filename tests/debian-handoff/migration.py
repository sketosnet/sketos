#!/usr/bin/python3
"""TEST FIXTURE ONLY. Explicit one-time transition for the reviewed Hearth preview 1 + dev build.
Run from the Mac launcher as administrator. Never run as a package hook.
"""
import base64, hashlib, json, os, pwd, shutil, stat, subprocess, sys, tempfile, time
from pathlib import Path

LEGACY_BINARY = 'fixture-only'
LIBRARY = Path('/var/lib/test-vault/TestLibrary')
IS_NAS = False
VERSION = '0.9.0~dev.20-1'
PACKAGE_SHA = 'afc9e3732efe5b0e701951cb6a8db707517f4a8bed4ea0e6eb28e943ab444e8a'
OLD = '67c73bcc8d9f559000528026bf552d28ade0a9dcb223d5185225f42abd570229'
NEW = '4bf68ea5be71adce4d2638679fc2e8bb3fc79022b01c8a31eb9f334594a9b4a8'
KEY = base64.b64decode('mDMEayxObhYJKwYBBAHaRw8BAQdAakV1dx2+kce4O+DjwHFllUeWU9RQLWEZJJieg1mX0CK0N1NrZXRvcyBBUFQgUmVsZWFzZSA8c2tldG9zbmV0QHVzZXJzLm5vcmVwbHkuZ2l0aHViLmNvbT6IrwQTFgoAVxYhBEZY4qZQHD+IkqWxEBzFfq+3b2NIBQJrLE5uGxSAAAAAAAQADm1hbnUyLDIuNSsxLjEyLDAsMwIbAwULCQgHAgIiAgYVCgkICwIEFgIDAQIeBwIXgAAKCRAcxX6vt29jSIVcAQDlFqsAcQWMCVTyO7V/uacwfeYtA6ymaE08xH1b1RQ0IQEAwwzZVjnmXOXo7GHqKrZPzxZAE1vsi9TDpT61PEZbegU=')
DATA = Path('/var/lib/hearth')
STATE = Path('/var/lib/hearth-deploy')
DEV = Path('/opt/hearth-development')
UNITS = Path('/etc/systemd/system/hearth.service.d')
CONF = Path('/etc/hearth/service.conf')
REMOVE = [UNITS/'50-development.conf', Path('/usr/local/sbin/hearth-dev-restart'),
          Path('/etc/sudoers.d/hearth-development'), Path('/etc/hearth/development.json')]
SOURCES = Path('/etc/apt/sources.list.d/sketos.sources')
KEYFILE = Path('/etc/apt/keyrings/sketos-archive-keyring.gpg')
SOURCE = f"""Types: deb
URIs: https://raw.githubusercontent.com/sketosnet/sketos/apt/dev
Suites: dev
Components: main
Architectures: amd64
Signed-By: {KEYFILE}
Check-Valid-Until: yes
""".encode()
DEB = f'sketos_{VERSION}_amd64.deb'
APT = ['apt-get','-o','DPkg::Lock::Timeout=60','-o','Dpkg::Options::=--force-confold','--no-install-recommends','-y']
DEPENDENCIES = ['dpkg-repack','ffmpeg','libimage-exiftool-perl','libheif-examples','libheif-plugin-libde265']

def guard(condition, why):
    if not condition:
        raise RuntimeError(why)
def run(*cmd, **kwargs):
    kwargs.setdefault('check',True)
    return subprocess.run(list(map(str,cmd)),**kwargs)
def read(*cmd):
    return run(*cmd,stdout=subprocess.PIPE,text=True).stdout.strip()
def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream,'sha256').hexdigest()
def service(field):
    return read('systemctl','show','hearth.service','--property='+field,'--value')
def regular(path):
    s = path.lstat()
    allowed=0o002 if path==UNITS/'vault.conf' and s.st_gid==0 else 0o022
    guard(stat.S_ISREG(s.st_mode) and s.st_uid==0 and not s.st_mode & allowed, 'Check owner and mode of '+str(path))
def secure_folder(path):
    for component in [path,*path.parents]:
        s=component.lstat()
        guard(stat.S_ISDIR(s.st_mode) and s.st_uid==0 and not s.st_mode & 0o022,'Unsafe path '+str(component))
def info(name):
    return read('dpkg-query','-W','-f=${db:Status-Abbrev} ${Version}',name).split()
def write_file(path,data):
    secure_folder(path.parent)
    with tempfile.NamedTemporaryFile(dir=path.parent,delete=False) as stream:
        stream.write(data)
        stream.flush()
        os.fchmod(stream.fileno(),0o644)
        os.fsync(stream.fileno())
    os.replace(stream.name,path)
def check_service(expected):
    run('/usr/lib/hearth/check-ready')
    pid=int(service('MainPID'))
    guard(pid>1 and service('User')=='hearth' and Path(f'/proc/{pid}/exe').samefile(expected),'Unexpected running binary')
    guard(service('ActiveState')=='active','Service not active')
def check_library():
    if IS_NAS:
        guard(bool(set(read('findmnt','-n','-o','FSTYPE','-T',LIBRARY).split()) & {'cifs','smb3','nfs','nfs4'}),'Network mount missing')
    for flag in ('-d','-r','-w'):
        run('runuser','-u','hearth','--','test',flag,LIBRARY)
def preflight():
    guard(read('dpkg','--print-architecture')=='amd64','Expected amd64')
    guard(info('hearth')==['ii','0.9.0~preview.1-1'],'Expected installed Hearth preview 1')
    guard(not read('dpkg','--audit'),'Resolve pending package operations first')
    guard(not (Path('/var/lib/dpkg/info/sketos.list')).exists(),'Sketos already installed')
    secure_folder(STATE)
    secure_folder(UNITS)
    for p in [STATE/'storage-contract',STATE/'initialized',STATE/'service-uid',STATE/'service-gid',CONF,UNITS/'vault.conf',*REMOVE]:
        regular(p)
    guard((STATE/'storage-contract').read_text().strip()==OLD,'Unexpected package storage contract')
    guard((Path('/usr/share/hearth/storage-contract')).read_text().strip()==OLD,'Inconsistent package contract')
    user = pwd.getpwnam('hearth')
    guard(user.pw_uid>0 and user.pw_uid==int((STATE/'service-uid').read_text()) and user.pw_gid==int((STATE/'service-gid').read_text()),'Service identity changed')
    for p in (DATA,DATA/'core'):
        guard(p.is_dir() and not p.is_symlink() and p.stat().st_uid==user.pw_uid,'Unexpected household path')
    guard(stat.S_IMODE(DATA.stat().st_mode)==0o700,'Unexpected household mode')
    for name in ('instance','state.json'):
        p=DATA/'core'/name
        guard(p.is_file() and not p.is_symlink() and p.stat().st_size>0,'Missing household '+name)
    guard(not os.path.lexists(DATA/'core/storage-location.json'),'Separate metadata storage requires a dedicated backup')
    guard(not (DATA/'core/Meta').is_symlink() and not (DATA/'core/Meta/hearth.sqlite').is_symlink(),'Linked metadata requires review')
    if IS_NAS:
        guard((DATA/'core/Meta/hearth.sqlite').is_file(),'Expected local library database')
    for p in REMOVE[:3]:
        guard('# Hearth development workflow; managed by dev-setup.py' in p.read_text(),'Unmanaged development file '+str(p))
    guard(set(service('DropInPaths').split())=={str(REMOVE[0]),str(UNITS/'vault.conf')},'Unexpected service overrides')
    guard('HEARTH_PORT=8790' in CONF.read_text().splitlines(),'Unexpected port')
    guard(service('UnitFileState')=='enabled','Expected enabled service')
    binary=DEV/'server-current/hearth-server'
    guard(digest(binary)==LEGACY_BINARY,'The active development build has changed')
    check_service(binary)
    check_library()
    guard(not read('systemctl','show','hearth-accounts.socket','--property=ActiveState','--value')=='active','Account bridge running')
    guard(not any(p in read('findmnt','-nr','-o','TARGET').splitlines() for p in [str(DATA),str(DATA/'core')]),'Separate data mounts require review')
    guard(not any(line.startswith(str(DATA)+'/') for line in read('findmnt','-nr','-o','TARGET').splitlines()),'Unexpected nested data mount')
    total=int(read('du','-sx','-B1',DATA).split()[0])
    guard(shutil.disk_usage('/var').free>total*3+4*1024**3,'Insufficient free space for backup and rehearsal')
    print('Checked package, running build, identity, household, space, port and mount.',flush=True)
def prepare(folder):
    if not KEYFILE.parent.exists():
        KEYFILE.parent.mkdir()
        KEYFILE.parent.chmod(0o755)
    for path,data in [(KEYFILE,KEY),(SOURCES,SOURCE)]:
        if path.exists() or path.is_symlink():
            regular(path)
            guard(path.read_bytes()==data,'Conflicting APT settings '+str(path))
        else:
            write_file(path,data)
    run('apt-get','-o','APT::Update::Error-Mode=any','update')
    target='sketos='+VERSION
    # Fetch by exact version from the pinned source and check the reviewed artifact independently.
    run('apt-get','-o','Dir::Etc::sourcelist='+str(SOURCES),'-o','Dir::Etc::sourceparts=-','download',target,cwd=folder)
    package=folder/DEB
    guard(digest(package)==PACKAGE_SHA,'Unexpected package digest')
    run('dpkg-deb','-x',package,folder/'stage')
    guard((folder/'stage/usr/share/hearth/storage-contract').read_text().strip()==NEW,'Unexpected new data format')
    run(*APT,'--no-remove','install',*DEPENDENCIES)
    run('dpkg-repack','hearth',cwd=folder)
    old=folder/'hearth_0.9.0~preview.1-1_amd64.deb'
    guard(old.is_file() and read('dpkg-deb','-f',old,'Package')=='hearth','No rollback package')
    plan=read(*APT,'-s','install',package)
    removed=[x.split()[1] for x in plan.splitlines() if x.startswith(('Remv ','Purg '))]
    changes=[x.split()[1] for x in plan.splitlines() if x.startswith('Inst ')]
    guard(removed==['hearth'] and changes==['sketos'],'APT has proposed additional package changes')
    return package,old

# Runs only on an isolated copy as the unprivileged service user in a transient
# systemd unit. It cannot contact the real network or see the real library.
PROBE = """
import json,sys,subprocess,time,urllib.request,os
from pathlib import Path
folder=Path(sys.argv[1])
core=folder/'household/core'
before=(core/'instance').read_bytes()
db=core/'Meta/hearth.sqlite'
if db.exists():
    import sqlite3
    con=sqlite3.connect(db.as_uri()+'?mode=ro',uri=True)
    con.execute('pragma trusted_schema=OFF')
    if con.execute('pragma quick_check').fetchall()!=[('ok',)]: raise SystemExit('Copy failed database check.')
    if con.execute('pragma user_version').fetchone()!=(1,): raise SystemExit('Unexpected data version.')
    if con.execute("select value from settings where key='instance'").fetchone()!=(before.decode().strip(),): raise SystemExit('Database instance mismatch.')
    con.close()
    print('Library integrity, schema and household ID verified.',flush=True)
elif (core/'workspace-created').exists():raise SystemExit('Missing Library database.')
proc=subprocess.Popen([str(folder/'hearth-server'),'--data',str(core),'--port','18791'],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
try:
    for _ in range(120):
        if proc.poll() is not None:
            raise SystemExit('Offline server failed to start.')
        try:
            with urllib.request.urlopen('http://127.0.0.1:18791/health',timeout=2) as r:
                state=json.load(r)
            if state.get('status')=='ready' and state.get('pid')==proc.pid:
                break
        except OSError:
            pass
        time.sleep(1)
    else: raise SystemExit('Offline health timeout.')
finally:
    if proc.poll() is None: proc.terminate()
    proc.wait(timeout=45)
if proc.returncode!=0 or before!=(core/'instance').read_bytes():raise SystemExit('Offline household check failed.')
"""
def copy_tree(src,dst):
    run('cp','-a','--one-file-system','--reflink=auto',src,dst)
def probe(folder):
    # Parent is root-owned. Only the copied store is writable by the service.
    with tempfile.TemporaryDirectory(dir='/var/lib',prefix='sketos-trial-') as name:
        work=Path(name)
        copy_tree(folder/'household',work/'household')
        shutil.copyfile(folder/'stage/usr/lib/hearth/hearth-server',work/'hearth-server')
        (work/'hearth-server').chmod(0o755)
        work.chmod(0o711)
        run('systemd-run','--wait','--collect','--pipe','--quiet','--uid=hearth','--gid=hearth',
            '-p','PrivateNetwork=yes','-p','PrivateDevices=yes','-p','ProtectHome=yes',
            '-p','PrivateTmp=yes','-p','ProtectSystem=strict','-p','NoNewPrivileges=yes',
            '-p','RestrictAddressFamilies=AF_INET AF_INET6','-p','InaccessiblePaths=/mnt -/media /var/lib/hearth /opt/hearth-development',
            '-p','ReadWritePaths='+str(work/'household'),'-p','UMask=0077','-p','RuntimeMaxSec=1800',
            '/usr/bin/python3','-I','-c',PROBE,work)
    print('Isolated startup and shutdown passed. Original household is still untouched.',flush=True)
def snapshot(folder):
    print('Copying the stopped household and verifying it byte for byte.',flush=True)
    copy_tree(DATA,folder/'household')
    run('diff','--no-dereference','-qr',DATA,folder/'household',stdout=subprocess.DEVNULL)
    for p in (STATE,Path('/etc/hearth'),UNITS,REMOVE[1],REMOVE[2]):
        copy_tree(p,folder/p.name)
    run('sync','-f',folder)
def restore_units(folder):
    for p in REMOVE:
        copyfrom=folder/p.name
        if p==REMOVE[0]:copyfrom=folder/UNITS.name/p.name
        if p==REMOVE[3]:copyfrom=folder/'hearth'/p.name
        if not p.exists():copy_tree(copyfrom,p)
    run('systemctl','daemon-reload')
def transition(folder,package,old):
    before=digest(DATA/'core/instance')
    conf=CONF.read_bytes()
    vault=(UNITS/'vault.conf').read_bytes()
    run('systemctl','stop','hearth.service')
    changed=False
    try:
        guard(service('ActiveState')=='inactive' and service('Result')=='success','Unclean service shutdown')
        snapshot(folder)
        probe(folder)
        guard(digest(DATA/'core/instance')==before and digest(package)==PACKAGE_SHA,'State changed during rehearsal')
        check_library()
        for p in REMOVE:
            p.unlink()
        run('systemctl','daemon-reload')
        # Explicit, version-specific adoption after the signed release has
        # successfully reopened a copy. Never relax the package's general guard.
        changed=True
        write_file(STATE/'storage-contract',(folder/'stage/usr/share/hearth/storage-contract').read_bytes())
        run(*APT,'install',package)
        guard(info('sketos')==['ii',VERSION],'Wrong installed package')
        check_service(Path('/usr/lib/hearth/hearth-server'))
        guard(digest(DATA/'core/instance')==before and CONF.read_bytes()==conf,'Household identity or configuration changed')
        guard((UNITS/'vault.conf').read_bytes()==vault and str(REMOVE[0]) not in service('DropInPaths'),'Unexpected override state')
        check_library()
        print('SUCCESS. Sketos Dev 20 is running on the original household at port 8790.',flush=True)
    except BaseException:
        print('The transition stopped. Checking recovery.',flush=True)
        if changed:
            # Never overwrite household writes or run an old package against
            # a newly opened database. Stop and retain both copies for review.
            run('systemctl','stop','hearth.service',check=False)
            run('systemctl','disable','hearth.service',check=False)
            print('Keep the service stopped. The original offline copy, deployment state, configuration and rollback .deb are in',folder,flush=True)
            raise
        if not REMOVE[0].exists():
            restore_units(folder)
        run('systemctl','start','hearth.service')
        check_service(DEV/'server-current/hearth-server')
        print('No package switch was made. Original service is running.',flush=True)
        raise
def main():
    guard(os.geteuid()==0 and sys.argv[1:]==['--apply'],'Administrator and explicit --apply required')
    os.umask(0o077)
    os.environ.clear()
    os.environ.update(PATH='/usr/sbin:/usr/bin:/sbin:/bin',HOME='/root',LC_ALL='C',DEBIAN_FRONTEND='noninteractive',NEEDRESTART_MODE='l')
    import fcntl
    lock=os.open('/run/sketos-transition.lock',os.O_CREAT|os.O_RDWR|os.O_NOFOLLOW,0o600)
    fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
    preflight()
    secure_folder(Path('/var/backups'))
    folder=Path(tempfile.mkdtemp(dir='/var/backups',prefix='hearth-before-sketos-'))
    print('Retain the root-only recovery directory:',folder,flush=True)
    package,old=prepare(folder)
    preflight()
    transition(folder,package,old)
if __name__=='__main__':main()
