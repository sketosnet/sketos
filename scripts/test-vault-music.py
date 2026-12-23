"""Exercise migration only on disposable, generated audio."""
import hashlib, importlib.util, json, os, time, unittest
from pathlib import Path
from unittest.mock import patch

def load(name):
    spec=importlib.util.spec_from_file_location(name,Path(__file__).with_name(name+'.py'))
    mod=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

music=load('test-music')
transfer=load('vault-music-import')
sha=lambda b:hashlib.sha256(b).hexdigest()

class Migration(music.fixtures.LargeFiles):
    test_upload_resume_existing_sparse_file_and_permissions=None
    launch=music.Music.launch
    call=music.Music.call
    items=music.Music.items

    def test_import(self):
        self.api('set-app',{'app':'music','enabled':True})
        self.stop()
        pkg=self.base/'pkg'
        pkg.mkdir()
        (pkg/'root').write_text(str(self.base))
        (pkg/'evidence').write_bytes(b'')
        (self.base/'originals').mkdir()
        manifest=dict(version=1,aliases=[],slots=[],evidence=sha(b''),files=[],songs=[],albums=[dict(id='album_number_01',title='Demo',artist='Example',year='',edition='',homemade=0)],pairs=[dict(lhs='song_number_01',rhs='song_number_02',decision='pending',evidence='Local audio · test')])
        for i in [1,2]:
            audio=music.audio(i)
            name=f'{i}.wav'
            (self.base/'originals'/name).write_bytes(audio)
            manifest['files'].append(dict(hash=sha(audio),name=name,path=f'Example/Demo/1-0{i} Song\x99 [{sha(audio)[:12]}].wav',source='originals/'+name,size=len(audio),tags={}))
            manifest['songs'].append(dict(id=f'song_number_0{i}',album='album_number_01',hash=sha(audio),title=name,artist='Test',disc=1,position=i,genre='',recording=''))
        raw=json.dumps(manifest).encode()
        (pkg/'manifest').write_bytes(raw)
        root=self.core/'Data'
        root.mkdir(mode=0o700,exist_ok=True)
        transfer.stage(pkg,root)
        stage=root/('.vault-music-'+sha(raw))
        with patch.dict(os.environ,HEARTH_VAULT_MUSIC_SHA256=sha(raw)):
            bad=stage/sha(music.audio(2))
            bad.write_bytes(b'corrupt')
            for status in ['error','complete']:
                self.start()
                for _ in range(100):
                    if (stage/status).exists():break
                    time.sleep(.05)
                self.assertTrue((stage/status).exists(),status)
                self.stop()
                if status=='error':bad.write_bytes(music.audio(2))
            self.start()
            self.token=self.api('login',{'user':'owner','password':'large file test password'})['token']
            self.key=self.launch()
            self.assertEqual(len(self.items('songs')),2)
            self.assertEqual(self.items('pairs')[0]['decision'],'pending')
            self.assertEqual((root/'Music/Example/Demo/02 Song_.wav').read_bytes(),music.audio(2))
if __name__=='__main__':unittest.main()
