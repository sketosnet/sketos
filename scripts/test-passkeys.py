"""Offline passkey enrollment and login with a disposable virtual authenticator."""
from contextlib import contextmanager
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
import os,importlib.util,unittest,re,http.client,time,json
spec=importlib.util.spec_from_file_location("fixture",Path(__file__).with_name('test-remote.py'))
fixture=importlib.util.module_from_spec(spec);spec.loader.exec_module(fixture)
class Passkeys(fixture.Remote):
    test_connector=None
    def start_tunnel(self):
        self.setup_connector()
        self.change('configure',fixture.DOMAIN)
        self.change('start')
        for _ in range(80):
            if (self.folder/'observed').exists():break
            time.sleep(.05)
        self.addr=re.search(r'http://(127[.]0[.]0[.]1:\d+)',(self.folder/'observed').read_text())[1]
        self.origin='https://'+fixture.DOMAIN

    def tunnel(self,method,path,body,headers):
        conn=http.client.HTTPConnection(self.addr,timeout=15)
        try:
            conn.request(method,path,body,{'Host':fixture.DOMAIN,'Origin':self.origin,'X-Hearth-Edge':'a'*64,**headers})
            resp=conn.getresponse()
            return resp,resp.read()
        finally:
            conn.close()

    def public(self,path,data=None,*,status=200,token=None,cookie=None):
        headers={}
        if token:headers['Authorization']='Bearer '+token
        if cookie:headers['Cookie']=cookie
        if data is not None:headers['Content-Type']='application/json'
        resp,body=self.tunnel('POST' if data is not None else 'GET',path,
                              json.dumps(data).encode() if data is not None else None,headers)
        self.assertEqual(resp.status,status,path)
        if status==200 and data is not None:return json.loads(body)

    @contextmanager
    def public_page(self):
        with sync_playwright() as pw:
            browser=pw.chromium.launch(executable_path=os.getenv('TEST_BROWSER'))
            page=browser.new_page()
            page.set_default_timeout(15000)
            page.on('pageerror',lambda e:print('Page error',e))
            cdp=page.context.new_cdp_session(page)
            cdp.send('WebAuthn.enable')
            auth=cdp.send('WebAuthn.addVirtualAuthenticator',{'options':dict(protocol='ctap2',transport='internal',hasResidentKey=True,hasUserVerification=True,isUserVerified=True,automaticPresenceSimulation=True)})
            def route(r):
                req=r.request
                if not req.url.startswith(self.origin+'/'):return r.abort()
                headers={k:v for k,v in req.all_headers().items() if k in ('authorization','cookie','content-type')}
                path=req.url[len(self.origin):].split('#')[0]
                resp,body=self.tunnel(req.method,path,req.post_data_buffer,headers)
                response_headers={k:v for k,v in resp.getheaders() if k.lower() in ('content-type','set-cookie','cache-control')}
                r.fulfill(status=resp.status,body=body,headers=response_headers)
            page.route('**/*',route)
            try:yield page,cdp,auth
            finally:browser.close()

    def test_passkeys(self):
        self.start_tunnel()
        self.api('add-user',dict(user='local',password='member test password'))
        self.api('passkey-login',status=403)
        self.api('passkey-invite',{'user':'person'},status=403)
        link=self.api('passkey-invite',dict(user='person',current_password=fixture.PASSWORD))['url']
        origin=self.origin
        with self.public_page() as (page,_,_):
            page.goto(link)
            expect(page.locator('#entry input')).to_have_count(0)
            page.get_by_text('Create my passkey').click()
            expect(page.locator('#username')).to_have_text('person')
            member=page.evaluate('session')
            self.public('/api/passkey-unlock',dict(ticket=member,current_password=fixture.PASSWORD),token=member,status=403)
            self.assertFalse(self.public('/api/status',{},token=member)['admin'])
            self.public('/api/logs',{},token=member,status=403)
            self.public('/admin/overview',cookie='__Host-hearth-browser='+member,status=403)
            self.api('login',dict(user='person',password='invalid'),status=401)
            page.evaluate('sessionStorage.clear()')
            page.context.clear_cookies()  # Exercise passkey login, not cookie restoration.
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

    def test_admin_passkey_and_password(self):
        self.start_tunnel()
        self.api('set-app',dict(app='photos',enabled=True))
        invite=dict(operation='admin',current_password=fixture.PASSWORD)
        self.api('passkey-invite',dict(operation='admin'),status=403)
        self.api('passkey-invite',dict(**invite,user='member'),status=403)
        self.api('passkey-invite',dict(user='owner',current_password=fixture.PASSWORD),status=400)
        self.public('/api/login',dict(user='owner',password=fixture.PASSWORD),status=403)
        self.public('/api/passkey-unlock',dict(current_password=fixture.PASSWORD),status=403)
        self.public('/api/passkey-invite',invite,status=403)
        for path in ('/admin','/admin/overview'):
            self.public(path,status=403)
            self.public(path,cookie='__Host-hearth-browser='+self.token,status=403)

        with self.public_page() as (page,cdp,auth):
            def first_factor(registering):
                page.goto('about:blank')
                if registering:
                    link=self.api('passkey-invite',invite)['url']
                    self.assertTrue(link.startswith(self.origin+'/#join-admin='))
                    page.goto(link)
                    expect(page.locator('#entry input')).to_have_count(0)
                with page.expect_response('**/api/passkey-finish') as result:
                    if registering:page.get_by_role('button',name='Create admin passkey').click()
                    else:page.goto(self.origin+'/')  # Automatic passkey prompt on a fresh visit.
                self.assertEqual(result.value.status,200)
                pending=result.value.json()
                self.assertNotIn('token',pending)
                self.assertIs(pending['registering'],registering)
                ticket=pending['adminUnlock']
                self.assertTrue(ticket)
                expect(page.locator('#admin-unlock input[name=current_password]')).to_be_visible()
                self.assertFalse(any(c['name']=='__Host-hearth-browser' for c in page.context.cookies()))
                self.public('/api/status',{},token=ticket,status=403)
                self.public('/admin',cookie='__Host-hearth-browser='+ticket,status=403)
                return ticket,link.split('#join-admin=')[1] if registering else None

            def unlock(ticket,button,password=fixture.PASSWORD,status=200):
                page.locator('#admin-unlock input[name=current_password]').fill(password)
                with page.expect_response('**/api/passkey-unlock') as result:
                    page.get_by_role('button',name=button,exact=True).click()
                self.assertEqual(result.value.status,status)
                # A ticket is spent on either outcome, even if a second request has the correct password.
                self.public('/api/passkey-unlock',dict(ticket=ticket,current_password=fixture.PASSWORD),status=403)
                if status!=200:
                    expect(page.locator('#entry-error')).to_be_visible()
                    expect(page.locator('#admin-unlock')).to_have_count(0)
                    return
                session=result.value.json()
                self.assertTrue(session['remoteAdmin'])
                expect(page.locator('#username')).to_have_text('owner')
                expect(page.locator('#admin-countdown')).to_be_visible()
                self.assertIsNone(page.evaluate("sessionStorage.getItem('hearth-core.session')"))
                cookie=next(c for c in page.context.cookies() if c['name']=='__Host-hearth-browser')
                self.assertTrue(cookie['secure'] and cookie['httpOnly'])
                self.assertEqual(cookie['value'],session['token'])
                return session['token']

            def logout(token):
                page.locator('#account').click()
                with page.expect_response('**/api/logout') as result:
                    page.get_by_role('button',name='Sign out',exact=True).click()
                self.assertEqual(result.value.status,200)
                cookie='__Host-hearth-browser='+token
                self.public('/api/status',{},token=token,status=403)
                self.public('/api/browser-session',{},cookie=cookie,status=401)
                self.public('/admin/overview',cookie=cookie,status=403)

            initial=self.api('status')
            self.assertEqual(initial['passkeyCount'],0)
            ticket,_=first_factor(True)
            self.assertEqual(self.api('status')['passkeyCount'],0)
            unlock(ticket,'Finish setup','incorrect password',403)
            self.assertEqual(self.api('status')['passkeyCount'],0)
            self.assertEqual(self.api('status')['sessions'],initial['sessions'])
            # Discard the orphan credential so login can only select the successfully enrolled key.
            cdp.send('WebAuthn.clearCredentials',auth)
            ticket,code=first_factor(True)
            self.assertEqual(self.api('status')['passkeyCount'],0)
            token=unlock(ticket,'Finish setup')
            self.assertEqual(self.api('status')['passkeyCount'],1)
            self.public('/api/passkey-register',dict(invitation=code),status=403)
            cookie='__Host-hearth-browser='+token
            for path in ('/admin','/admin/overview'):
                self.public(path,token=token,status=403)
                self.public(path,cookie=cookie)
            self.assertEqual(page.goto(self.origin+'/admin/overview').status,200)
            expect(page.locator('#admin-countdown')).to_be_visible()
            self.assertIsNone(page.evaluate("sessionStorage.getItem('hearth-core.session')"))
            status=self.public('/api/status',{},token=token)
            self.assertTrue(status['admin'])
            self.assertTrue(status['remoteAdmin'])
            self.assertEqual(status['user'],'owner')
            self.assertFalse(status['keepSignedIn'])
            self.assertTrue(0 < status['adminSecondsLeft'] <= 900)
            self.assertNotIn('remote',status)
            self.assertNotIn('httpsSetup',status)
            self.public('/admin/remote-access',cookie=cookie,status=403)
            self.api('status',token=token,status=403)
            files=self.public('/api/launch',dict(app='files'),token=token)['token']
            self.api('status',token=files,status=403)
            self.public('/admin/overview',cookie='__Host-hearth-browser='+files,status=403)
            self.public('/file-api/ticket',dict(file='library'),token=files,status=403)
            self.public('/file-api/content/library',token=files,status=403)
            self.public('/file-api/roots',{},token=files,status=403)
            self.public('/photos-api/save-naming',{},token=token,status=403)
            self.public('/photos-api/scan',{},token=token,status=403)
            self.assertIn('sections',self.public('/api/logs',{},token=token))
            place=dict(title='Lake',latitude=40.25,longitude=-73.75,radius=100)
            self.assertEqual(self.public('/photos-api/save-place',place,token=token)['name'],'Lake')
            for action,params in (
                ('keep-session',dict(enabled=True)),
                ('clear-logs',{}),
                ('backup',{}),
                ('set-app',dict(app='files',enabled=False)),
                ('configure-storage',{}),
                ('remote',dict(operation='stop',current_password=fixture.PASSWORD)),
                ('passkey-invite',invite),
                ('passkey-clear',dict(current_password=fixture.PASSWORD)),
                ('change-password',dict(current_password=fixture.PASSWORD,password='replace test password')),
                ('add-user',dict(user='other',password='another test password')),
            ):
                self.public('/api/'+action,params,token=token,status=403)
            logout(token)

            ticket,_=first_factor(False)
            unlock(ticket,'Unlock admin','incorrect password',403)
            self.assertEqual(self.api('status')['sessions'],initial['sessions'])
            ticket,_=first_factor(False)
            token=unlock(ticket,'Unlock admin')
            self.assertTrue(self.public('/api/status',{},token=token)['admin'])
            self.change('stop')
            self.change('start')
            self.public('/api/status',{},token=token,status=403)
if __name__=='__main__':unittest.main()
