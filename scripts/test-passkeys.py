"""Offline passkey enrollment and login with a disposable virtual authenticator."""
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
import os,importlib.util,unittest,re,http.client,time,json
spec=importlib.util.spec_from_file_location("fixture",Path(__file__).with_name('test-remote.py'))
fixture=importlib.util.module_from_spec(spec);spec.loader.exec_module(fixture)
class Passkeys(fixture.Remote):
    test_connector=None
    def test_passkeys(self):
        self.setup_connector()
        self.change('configure',fixture.DOMAIN)
        self.api('add-user',dict(user='local',password='member test password'))
        self.change('start')
        for _ in range(80):
            if (self.folder/'observed').exists():break
            time.sleep(.05)
        addr=re.search(r'http://(127.0.0.1:\d+)',(self.folder/'observed').read_text())[1]
        self.api('passkey-login',status=403)
        self.api('passkey-invite',{'user':'person'},status=403)
        link=self.api('passkey-invite',dict(user='person',current_password=fixture.PASSWORD))['url']
        origin='https://'+fixture.DOMAIN
        with sync_playwright() as pw:
            browser=pw.chromium.launch(executable_path=os.getenv('TEST_BROWSER'))
            page=browser.new_page()
            page.set_default_timeout(6000)
            page.on('pageerror',lambda e:print('Page error',e))
            cdp=page.context.new_cdp_session(page)
            cdp.send('WebAuthn.enable')
            cdp.send('WebAuthn.addVirtualAuthenticator',{'options':dict(protocol='ctap2',transport='internal',hasResidentKey=True,hasUserVerification=True,isUserVerified=True,automaticPresenceSimulation=True)})
            def route(r):
                req=r.request
                if not req.url.startswith(origin+'/'):return r.abort()
                headers={'Host':fixture.DOMAIN,'Origin':origin,'X-Hearth-Edge':'a'*64}
                if 'authorization' in req.headers:headers['authorization']=req.headers['authorization']
                conn=http.client.HTTPConnection(addr,timeout=5)
                path=req.url[len(origin):]
                conn.request(req.method,path,req.post_data_buffer,headers)
                resp=conn.getresponse();body=resp.read()
                if resp.status>=400:print(path,resp.status,body[:55])
                r.fulfill(status=resp.status,body=body,content_type=resp.getheader('Content-Type','text/plain'))
                conn.close()
            page.route('**/*',route)
            page.goto(link)
            expect(page.locator('#entry input')).to_have_count(0)
            page.get_by_text('Create my passkey').click()
            expect(page.locator('#username')).to_have_text('person')
            self.api('login',dict(user='person',password='invalid'),status=401)
            page.evaluate('sessionStorage.clear()')
            page.reload()
            expect(page.locator('#username')).to_have_text('person')
            self.assertTrue(page.evaluate('state.passwordless'))
            page.locator('#account').click()
            page.get_by_text('Passkeys',exact=True).click()
            expect(page.locator('dialog input[name=password]')).to_have_count(0)
            page.keyboard.press('Escape')
            page.goto(origin+'/apps/photos')
            page.goto(link)
            page.get_by_text('Create my passkey').click()
            expect(page.get_by_text('Couldn’t join.',exact=False)).to_be_visible()
            self.api('passkey-invite',dict(operation='existing',user='owner',current_password=fixture.PASSWORD),status=400)
            existing=self.api('passkey-invite',dict(operation='existing',user='local',current_password=fixture.PASSWORD))['url']
            page.goto(origin+'/apps/photos')
            page.goto(existing)
            page.get_by_text('Create my passkey').click()
            expect(page.locator('#username')).to_have_text('local')
            self.api('login',dict(user='local',password='member test password'))
            page.evaluate('sessionStorage.clear()')
            page.goto(origin+'/')
            expect(page.locator('#entry input')).to_have_count(0)
            browser.close()
if __name__=='__main__':unittest.main()
