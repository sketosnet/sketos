"""Run with the Sketos UI test venv. No external connections or customer data."""
import importlib.util, os, unittest
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location("remote",Path(__file__).with_name("test-remote.py"))
remote=importlib.util.module_from_spec(spec)
spec.loader.exec_module(remote)
class Console(remote.Remote):
    test_connector=None
    def test_controls(self):
        self.setup_connector()
        with sync_playwright() as playwright:
            browser=playwright.chromium.launch(executable_path=os.getenv("TEST_BROWSER"))
            page=browser.new_page(viewport={"width":1120,"height":820})
            page.set_default_timeout(5000)
            errors=[]
            page.on('pageerror',lambda e:errors.append(str(e)))
            url='http://'+self.host
            page.route('**/*',lambda route:route.continue_() if route.request.url.startswith(url+'/') else route.abort())
            page.goto(url+'/admin/remote-access')
            page.locator('input[name=user]').fill('owner')
            page.locator('input[name=password]').fill(remote.PASSWORD)
            def click(label):page.get_by_role('button',name=label,exact=True).click()
            click('Sign in')
            expect(page.get_by_text('Enable private HTTPS',exact=True)).to_be_visible()
            page.set_viewport_size({'width':390,'height':844})
            page.get_by_label("Domain you own").fill("example.org")
            click("Continue")
            host=page.get_by_role("button",name="Set hostname",exact=True)
            expect(host).to_be_in_viewport()
            expect(page.get_by_text("Check in Cloudflare",exact=True)).to_have_count(0)
            expect(page.locator(".setup-step").first).not_to_have_attribute("open","")
            if os.getenv("HEARTH_UI_CAPTURE"):page.screenshot(path=os.environ["HEARTH_UI_CAPTURE"]+".mobile.png")
            host.click()
            expect(page.locator("dialog input[name=hostname]")).to_have_value("hearth.example.org")
            page.keyboard.press("Escape")
            click("Expand all steps")
            expect(page.locator(".setup-step[open]")).to_have_count(4)
            expect(page.locator(".setup-checklist")).to_have_count(4)
            assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
            click("Collapse all steps")
            expect(page.locator(".setup-step[open]")).to_have_count(0)
            # Emulate the private setup state, never issuing a real certificate.
            def stage(phase,**extra):
                page.evaluate("""s=>{
                    state.httpsSetup=s;
                    const root=document.querySelectorAll('.setup-content')[1];
                    root.parentElement.open=true;
                    root.replaceChildren();
                    privateSetup(root,false);
                }""",dict(domain='example.org',name='setup.example.org',phase=phase,port=8443,ip='192.168.1.22',**extra))
                assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
            stage('address')
            click('Connect Cloudflare')
            expect(page.get_by_text('Enable private HTTPS',exact=True).last).to_be_visible()
            page.keyboard.press('Escape')
            stage('authorizing',approval=dict(phase='approve',url='https://dash.cloudflare.com/oauth2/device',code='ABCD-EFGH'))
            expect(page.get_by_text('ABCD-EFGH')).to_be_visible()
            stage('dns',txt='testing'*7)
            expect(page.get_by_text('Done · Check TXT')).to_be_visible()
            stage('ready')
            expect(page.get_by_role('link',name='Open secure setup')).to_have_attribute('href','https://setup.example.org:8443/admin/remote-access')
            page.evaluate("render()")
            page.set_viewport_size({'width':1120,'height':820})
            def edit(label,fields):
                click(label)
                modal=page.get_by_role("dialog")
                for k,v in fields.items():modal.locator('input[name='+k+']').fill(v)
                modal.locator('input[name=current_password]').fill(remote.PASSWORD)
                if label=='Start tunnel':modal.get_by_role('checkbox').check()
                modal.get_by_role('button',name=label,exact=True).click()
                expect(modal).not_to_be_visible()
            edit('Set hostname',{'hostname':remote.DOMAIN})
            from urllib.parse import urlsplit,parse_qs,urlencode
            seen=[]
            def fake_cloudflare(route):
                params=parse_qs(urlsplit(route.request.url).query)
                seen.append(params)
                route.fulfill(status=200,content_type="text/html",body="<p>Test consent</p>")
            page.route("https://dash.cloudflare.com/oauth2/auth**",fake_cloudflare)
            page.get_by_text("Connect the public tunnel",exact=True).click()
            page.get_by_text("Advanced · Use your own OAuth client").click()
            click("Set up Cloudflare")
            page.locator('input[name=client]').fill('disposable-client')
            page.locator('input[name=scopes]').fill('zone.read dns.write')
            click("Continue to Cloudflare")
            expect(page.get_by_text('Test consent')).to_be_visible()
            self.assertEqual(seen[0]['code_challenge_method'],['S256'])
            self.assertNotIn('code_verifier',seen[0])
            callback=seen[0]['redirect_uri'][0]
            self.assertEqual(callback,url+'/admin/remote-access')
            page.goto(callback+'?'+urlencode(dict(state=seen[0]['state'][0],code='test-grant')))
            expect(page.get_by_text('Finish Cloudflare setup')).to_be_visible()
            self.assertEqual(page.url,callback)
            page.keyboard.press("Escape")
            expect(page.get_by_text("Trust a device",exact=True)).to_have_count(0)
            page.set_viewport_size({'width':390,'height':844})
            edit('Start tunnel',{})
            expect(page.get_by_text('Connector running',exact=True).first).to_be_visible()
            if os.getenv("HEARTH_UI_CAPTURE"):page.screenshot(path=os.environ['HEARTH_UI_CAPTURE'])
            page.set_viewport_size({'width':390,'height':844})
            click('Create setup link')
            page.locator('dialog input[name=user]').fill('testmember')
            page.locator('dialog input[name=current_password]').fill(remote.PASSWORD)
            click('Create invitation')
            expect(page.get_by_text("Single-use link · 15 minutes")).to_be_visible()
            page.keyboard.press("Escape")
            assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
            edit('Stop tunnel',{})
            self.assertFalse(errors,errors)
            browser.close()
if __name__=="__main__":unittest.main()
