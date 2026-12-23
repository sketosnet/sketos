"""Persistent session credentials, tab sharing and logout using disposable Core."""
import importlib.util
import json
import os
from pathlib import Path
import unittest


spec=importlib.util.spec_from_file_location("fixture",Path(__file__).with_name("test-large-files.py"))
fixture=importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixture)


class BrowserSessions(fixture.LargeFiles):
    test_upload_resume_existing_sparse_file_and_permissions=None

    def test_restart_and_logout(self):
        headers,body=self.request("POST","/api/login",json.dumps({"user":"owner","password":"large file test password"}),{"Content-Type":"application/json"},token="")
        token=json.loads(body)["token"]
        cookie=headers["set-cookie"].split(";")[0]
        self.assertIn("HttpOnly",headers["set-cookie"])
        self.assertIn("SameSite=Strict",headers["set-cookie"])
        self.assertNotIn(token,(self.core/"sessions-v1.json").read_text())
        self.api("keep-session",{"enabled":True},token=token)
        self.stop(); self.start()
        self.assertTrue(self.api("status",token=token)["keepSignedIn"])
        headers,body=self.request("POST","/api/browser-session","{}",{"Content-Type":"application/json","Cookie":cookie},token="")
        self.assertEqual(json.loads(body)["token"],token)
        self.request("POST","/api/logout","{}",{"Cookie":cookie},token=token)
        self.stop();self.start()
        self.api("status",token=token,status=401)
        self.request("POST","/api/browser-session","{}",{"Cookie":cookie},token="",status=401)

    def test_tabs(self):
        browser_path=os.environ.get("HEARTH_TEST_BROWSER")
        if not browser_path:self.skipTest("Browser not requested")
        from playwright.sync_api import sync_playwright,expect
        with sync_playwright() as pw:
            browser=pw.chromium.launch(executable_path=browser_path)
            context=browser.new_context()
            first=context.new_page()
            url="http://"+self.host
            first.goto(url)
            first.get_by_label("Username",exact=True).fill("owner")
            first.get_by_label("Password",exact=True).fill("large file test password")
            first.get_by_role("button",name="Sign in",exact=True).click()
            expect(first.get_by_role("button",name="My account")).to_be_visible()
            second=context.new_page()
            second.goto(url)
            expect(second.get_by_role("button",name="My account")).to_be_visible()
            self.assertEqual(first.evaluate("sessionStorage.getItem('hearth-core.session')"),second.evaluate("sessionStorage.getItem('hearth-core.session')"))
            first.get_by_role("button",name="My account").click()
            first.get_by_role("button",name="Sign out",exact=True).click()
            expect(second.get_by_label("Username",exact=True)).to_be_visible()
            browser.close()


if __name__=="__main__":unittest.main()
