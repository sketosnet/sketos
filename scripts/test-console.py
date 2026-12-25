"""Exercise the embedded console against a disposable, loopback-only server."""
import re
import argparse
import importlib.util
import threading
from http.server import ThreadingHTTPServer
from urllib.parse import urlsplit
import os
import secrets
import subprocess
import tempfile
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


def check_pending_saves(page):
    """Hold a real write until the submitted editor is locked or replaced."""
    modal = page.locator("#dialog")
    title = modal.get_by_label("Title", exact=True)
    body = modal.get_by_label("Markdown", exact=True)

    def button(name):
        return page.get_by_role("button", name=name, exact=True)

    # Keep interception active across the write and its immediate list fetch.
    # Tearing down a one-shot handler during that fetch can stall Chromium.
    held = []
    hold_next = False

    def intercept_save(route):
        nonlocal hold_next
        if hold_next:
            hold_next = False
            held.append(route)
        else:
            route.continue_()

    page.route("**/api/save-item", intercept_save)

    def pending(name):
        nonlocal hold_next
        button("New note").click()
        title.fill(name)
        body.fill("Flour")
        hold_next = True
        with page.expect_request("**/api/save-item"):
            button("Save").click()
        expect(button("Saving…")).to_be_disabled()
        expect(title).to_be_disabled()
        expect(body).to_be_disabled()
        assert len(held) == 1
        return held.pop()

    def release(route):
        with page.expect_response("**/api/items") as refreshed, page.expect_response("**/api/save-item") as saved:
            route.continue_()
        assert saved.value.ok and refreshed.value.ok

    release(pending("Slow note"))
    expect(modal).not_to_be_visible()
    page.locator(".item-row").filter(has_text="Slow note").click()
    expect(modal).to_contain_text("Flour")
    button("Close").click()

    # A real error in the current editor must leave a retryable draft.
    pending("Retry note").fulfill(status=503, body="Please retry")
    expect(page.locator("#error")).to_have_text("Please retry")
    expect(body).to_be_editable()
    expect(body).to_have_value("Flour")
    body.fill("Flour and sugar")
    button("Save").click()
    expect(modal).not_to_be_visible()
    page.locator(".item-row").filter(has_text="Retry note").click()
    expect(modal).to_contain_text("Flour and sugar")
    button("Close").click()

    for failed in (False, True):
        first = "Earlier failure" if failed else "Earlier success"
        route = pending(first)
        button("Close").click()
        button("New note").click()
        title.fill("Next draft")
        body.fill("Keep this draft")
        if failed:
            route.fulfill(status=503, body="First save failed")
            expect(page.locator("#view")).to_contain_text("First save failed")
        else:
            release(route)
            expect(page.locator(".item-row").filter(has_text=first)).to_be_visible()
        expect(modal).to_be_visible()
        expect(title).to_have_value("Next draft")
        expect(body).to_have_value("Keep this draft")
        expect(body).to_be_focused()
        expect(button("Save")).to_be_enabled()
        expect(page.locator("#error")).to_be_empty()
        page.once("dialog", lambda prompt: prompt.dismiss())
        button("Close").click()
        expect(body).to_have_value("Keep this draft")
        page.once("dialog", lambda prompt: prompt.accept())
        button("Close").click()

    page.unroute("**/api/save-item", intercept_save)


def check_file_names(page):
    modal = page.locator("#dialog")
    picker = modal.locator("input[type=file]")
    name = modal.get_by_label("File name", exact=True)
    warning = modal.locator(".file-warning")

    def choose(filename, data):
        picker.set_input_files({"name": filename, "mimeType": "application/octet-stream", "buffer": data})

    def click(label):
        page.get_by_role("button", name=label, exact=True).click()

    def save_and_check(filename, data):
        click("Save")
        expect(modal).not_to_be_visible()
        page.locator(".item-row").filter(has_text=filename).click()
        with page.expect_download() as event:
            click("Download")
        assert event.value.suggested_filename == filename
        assert event.value.path().read_bytes() == data

    click("Import file")
    choose("first.txt", b"old")
    expect(name).to_have_value("first.txt")
    choose("second.csv", b"x,y\n1,2")
    expect(modal.locator(".drop-queue li")).to_have_count(2)
    expect(name).to_be_hidden()
    click("Remove first.txt")
    expect(name).to_have_value("second.csv")
    expect(warning).to_be_hidden()
    save_and_check("second.csv", b"x,y\n1,2")
    click("Edit")
    choose("replacement.bin", b"\x01\xff")
    expect(name).to_have_value("second.csv")
    expect(warning).to_contain_text("replacement.bin")
    expect(warning).to_contain_text("second.csv")
    save_and_check("second.csv", b"\x01\xff")
    click("Close")

    click("Import file")
    choose("one.txt", b"first")
    name.fill("Deliberate.txt")
    choose("two.CSV", b"\x00second")
    expect(modal.locator(".drop-queue li")).to_have_count(2)
    click("Remove one.txt")
    expect(name).to_have_value("Deliberate.txt")
    expect(warning).to_contain_text("two.CSV")
    name.fill("Deliberate.csv")
    expect(warning).to_be_hidden()
    name.fill("Deliberate.txt")
    expect(warning).to_contain_text("Deliberate.txt")
    save_and_check("Deliberate.txt", b"\x00second")
    click("Close")


def check_task_access(owner, password):
    """Compare the owner's grants with the recipient's independent session."""
    modal = owner.locator("#dialog")
    access = modal.locator(".task-access")
    task = "Gather eggs"

    def click(page, label):
        page.get_by_role("button", name=label, exact=True).click()

    def open_task(page):
        page.locator(".item-row").filter(has_text=task).click()
        expect(page.locator("#dialog")).to_be_visible()

    def grant():
        access.get_by_label("Username", exact=True).fill("bea")
        click(access, "Grant read access")
        expect(access).to_contain_text("Direct read grant")

    def roles(assigned, direct):
        reason = "Assignment" if assigned else "Direct read grant"
        if assigned and direct:
            reason += " · Direct read grant"
        abilities = "Can read, complete and reopen" if assigned else "Read only"
        row = access.locator(".task-person")
        expect(row).to_have_count(1)
        expect(row).to_contain_text("bea")
        expect(row).to_contain_text(reason)
        expect(row).to_contain_text(abilities)
        expect(row.get_by_role("button", name="Remove read grant")).to_have_count(int(direct))
        expect(row.get_by_role("button", name="Unassign")).to_have_count(int(assigned))
        click(member, "Refresh")
        open_task(member)
        mine = member.locator("#dialog .task-access")
        expect(mine).to_contain_text(reason)
        expect(mine).to_contain_text(abilities)
        expect(member.get_by_role("button", name="Complete", exact=True)).to_have_count(int(assigned))
        expect(mine.get_by_role("button")).to_have_count(0)
        click(member, "Close")

    click(owner, "New task")
    modal.get_by_label("Task", exact=True).fill(task)
    modal.get_by_label("Assign to username", exact=True).fill("bea")
    click(owner, "Save")
    open_task(owner)
    member = owner.context.browser.new_page(locale="en-US")
    member.set_default_timeout(10000)
    try:
        member.goto(owner.url)
        member.get_by_label("Username", exact=True).fill("bea")
        member.get_by_label("Password", exact=True).fill(password)
        click(member, "Sign in and open Tasks")
        expect(member.locator("#rail")).not_to_contain_text("Overview")
        roles(True, False)
        grant()
        roles(True, True)
        expect(access).to_contain_text("Remove both")
        owner.set_viewport_size({"width": 360, "height": 800})
        assert modal.evaluate("d => d.scrollWidth <= d.clientWidth + 1")
        click(access, "Remove read grant")
        expect(access).to_contain_text("Read grant removed")
        roles(True, False)
        owner.set_viewport_size({"width": 1366, "height": 900})
        grant()
        click(access, "Unassign")
        expect(access).to_contain_text("Assignment removed")
        roles(False, True)
        click(access, "Remove read grant")
        expect(access).to_contain_text("Only you have access")
        with member.expect_response("**/api/items"):
            click(member, "Refresh")
        expect(member.locator(".item-row").filter(has_text=task)).to_have_count(0)
        click(owner, "Close")
    finally:
        member.close()


def check_household_ui(owner, password):
    """Use real member sessions and the administrator's independent browser."""
    url = owner.url.split("/apps/")[0].rstrip("/")
    member = owner.context.browser.new_page(locale="en-US", viewport={"width": 390, "height": 844})
    member.set_default_timeout(12000)
    errors = []
    member.on("pageerror", lambda err: errors.append(str(err)))
    view = member.locator("#view")
    html = member.locator("html")
    appearance = member.locator("#appearance")

    def click(name):
        member.get_by_role("link" if name=="Sketos" else "button", name=name, exact=True).click()

    def sign_in(label="Sign in"):
        member.get_by_label("Username", exact=True).fill("bea")
        member.get_by_label("Password", exact=True).fill(password)
        click(label)

    def admin(action, data):
        owner.evaluate("([name, fields]) => request(name, fields)", [action, data])

    def check_width():
        assert member.evaluate("""() => document.documentElement.scrollWidth <= innerWidth + 1 &&
            [...document.querySelectorAll("dialog[open]")].every(d => d.scrollWidth <= d.clientWidth + 1)""")

    def choose(text):
        appearance.get_by_text(text, exact=True).click()

    try:
        member.goto(url)
        sign_in()
        expect(member.locator(".launch")).to_have_count(5)
        expect(view.get_by_role("link", name="Notes")).to_have_count(0)
        expect(member.locator("#enter-admin")).to_be_hidden()
        expect(member.locator(".launch").last).to_be_in_viewport()
        expect(view.get_by_role("link", name="Tasks")).to_have_attribute("href", "/apps/tasks")
        member.locator("#account").click()
        expect(member.locator("#current-look")).to_have_text("Cobalt & Copper · Normal")
        member.locator("#current-look").click()
        appearance.get_by_role("radio", name="Green").focus()
        member.keyboard.press("ArrowRight")
        expect(appearance.get_by_role("radio", name="Purple")).to_be_checked()
        click("Cancel")
        expect(html).to_have_attribute("data-accent", "cobalt")
        click("Sketos")
        member.get_by_role("link", name="Tasks", exact=True).click()
        expect(member).to_have_url(url + "/apps/tasks")
        expect(member).to_have_title("Tasks · Sketos")
        click("Shortcuts")
        expect(member.locator("#dialog")).to_contain_text(url + "/apps/tasks")
        member.get_by_text("Add to Home Screen", exact=True).click()
        expect(member.locator("#dialog")).to_contain_text("same Wi-Fi")
        click("Close")
        member.reload()
        member.locator("#account").click()
        member.locator("#current-look").click()
        for width in [1366, 360]:
            member.set_viewport_size({"width": width, "height": 820})
            for accent, key in [("Cobalt & Copper", "cobalt"), ("Green", "green"), ("Purple", "purple")]:
                choose(accent)
                scales = []
                for density in ["Tight", "Normal", "Comfy"]:
                    choose(density)
                    sample = appearance.locator(".sample")
                    expect(sample).to_have_attribute("data-accent", key)
                    expect(sample).to_have_attribute("data-density", density.lower())
                    scales.append(sample.evaluate("e=>parseFloat(getComputedStyle(e).fontSize)"))
                    check_width()
                assert scales[0] < scales[1] < scales[2]
        member.route("**/api/appearance", lambda r: r.fulfill(status=503, body="Retry"), times=1)
        click("Save changes")
        expect(appearance).to_contain_text("Cobalt & Copper · Normal is still displayed")
        expect(html).to_have_attribute("data-accent", "cobalt")
        click("Save changes")
        expect(appearance).to_be_hidden()
        expect(member.locator("#current-look").locator("..")).to_be_focused()
        expect(html).to_have_attribute("data-accent", "purple")
        expect(html).to_have_attribute("data-density", "comfy")
        expect(owner.locator("html")).to_have_attribute("data-accent", "cobalt")
        check_width()
        click("Sign out")
        expect(html).to_have_attribute("data-accent", "cobalt")
        expect(html).to_have_attribute("data-density", "normal")
        member.goto(url + "/apps/notes")
        sign_in("Sign in and open Notes")
        expect(view).to_contain_text("Your access changed")
        expect(view).not_to_contain_text("Garden")
        click("Go to Apps")
        expect(html).to_have_attribute("data-accent", "purple")
        expect(html).to_have_attribute("data-density", "comfy")
        admin("space-directory", {"spaces":{"op":"member","space":owner.evaluate("state.spaceDirectory.find(s=>s.name==='Adults').id"),"user":"bea","enabled":True}})
        member.reload()
        expect(member.locator(".launch")).to_have_count(6)
        member.get_by_role("link", name="Notes", exact=True).click()
        expect(member).to_have_title("Notes · Sketos")
        expect(member.locator("#actions")).to_contain_text("New note")
        admin("space-directory", {"spaces":{"op":"member","space":owner.evaluate("state.spaceDirectory.find(s=>s.name==='Adults').id"),"user":"bea","enabled":False}})
        member.evaluate("recheck()")
        expect(view).to_contain_text("Your access changed")
        expect(member.locator("#actions")).to_be_empty()
        click("Sketos")
        member.get_by_role("link", name="Tasks", exact=True).click()
        expect(member.locator("#actions")).to_contain_text("New task")
        member.go_back()
        expect(member.locator(".launch")).to_have_count(5)
        member.go_forward()
        expect(member).to_have_url(url + "/apps/tasks")
        expect(member.locator("#actions")).to_contain_text("New task")
        member.locator("#app-toggle").click()
        expect(member.locator("#app-picker")).to_be_visible()
        expect(member.locator("#app-picker a[href^='/admin/']")).to_have_count(0)
        member.goto(url + "/admin/activity")
        expect(member).to_have_url(url + "/")
        expect(member.locator("#rail")).to_be_hidden()
        member.goto(url + "/apps/tasks")
        expect(member.locator("#actions")).to_contain_text("New task")
        member.evaluate("request('logout')")
        member.evaluate("recheck()")
        expect(html).to_have_attribute("data-accent", "cobalt")
        expect(view).to_be_empty()
        expect(member.locator("#entry-error")).to_contain_text("session ended")
        sign_in("Sign in and open Tasks")
        expect(member.locator("#actions")).to_contain_text("New task")
        expect(html).to_have_attribute("data-accent", "purple")
        admin("set-app", {"app": "tasks", "enabled": False})
        member.reload()
        expect(view).to_contain_text("Your access changed")
        admin("set-app", {"app": "tasks", "enabled": True})
        click("Check again")
        expect(member.locator("#actions")).to_contain_text("New task")
        member.route("**/api/status", lambda r: r.abort(), times=1)
        member.reload()
        expect(member.locator("#title")).to_have_text("Server unavailable")
        click("Try again")
        expect(member.locator("#actions")).to_contain_text("New task")
        expect(member.locator("#enter-admin")).to_be_hidden()
        assert not errors, errors
    finally:
        member.close()


def exercise(page, url, root):
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.set_default_timeout(10000)
    modal = page.locator("#dialog")
    view = page.locator("#view")

    def click(name):
        if name == "Admin":
            page.locator("#app-toggle").click()
            page.locator("#app-picker").get_by_role("link", name="Admin", exact=True).click()
            return
        role = "link" if name in {"Notes", "Files", "People", "Tasks", "Events", "Mail", "Sketos"} else "button"
        if role=="link" and name!="Sketos" and not page.get_by_role(role,name=name,exact=True).is_visible():
            page.locator("#app-toggle").click()
        page.get_by_role(role, name=name, exact=True).click()

    def fill(label, value):
        page.get_by_label(label, exact=True).fill(value)

    def open_row(name):
        expect(modal).not_to_be_visible()
        page.locator(".item-row").filter(has_text=name).first.click()
        expect(modal).to_be_visible()

    def check_download(extension, data):
        with page.expect_download() as info:
            click("Download")
        download = info.value
        assert download.suggested_filename.endswith(extension)
        assert data in download.path().read_bytes()

    page.goto(url)
    password = secrets.token_hex(20)
    fill("Server name", "Hill House")
    expect(page.locator(".host-preview")).to_contain_text("hillhouse.local")
    fill("Administrator username", "alex")
    fill("New password", password)
    click("Create server")
    expect(view).to_have_text("Server not setup with Apps yet - contact the server admin.")
    expect(view.get_by_text("My account", exact=True)).to_have_count(0)
    expect(page.locator("#enter-admin")).to_have_count(0)
    expect(page.locator("#title")).to_be_hidden()
    click("Admin")
    expect(page.locator("#app-toggle")).to_be_visible()
    expect(view).to_contain_text("0 apps")
    expect(view).to_contain_text("This computer only")
    click("Activity")
    expect(page).to_have_url(re.compile(r"/admin/activity$"))
    page.reload()
    expect(page.locator("#title")).to_have_text("Activity")
    page.go_back()
    expect(page).to_have_url(re.compile(r"/admin/overview$"))
    expect(page.locator("#title")).to_have_text("Hill House")
    page.go_forward()
    expect(page.locator("#title")).to_have_text("Activity")
    click("Network")
    expect(page.locator("#title")).to_have_text("Network")
    expect(view.get_by_role("switch",name="LAN access",exact=True)).to_be_visible()
    if page.get_by_role("switch", name="LAN access", exact=True).count() and page.get_by_role("switch", name="LAN access", exact=True).is_enabled():
        expect(view.get_by_label("Local hostname", exact=True)).to_have_value("sketos")
        expect(view).to_contain_text(".local")
        # Simulate cancelling native authorization; never invoke the OS dialog in tests.
        page.route("**/api/dev-network", lambda route: route.fulfill(status=400, body="LAN setup was cancelled."))
        toggle=page.get_by_role("switch", name="LAN access", exact=True)
        expect(toggle).not_to_be_checked()
        toggle.press("Space")
        expect(page.locator("#toast")).to_contain_text("cancelled")
        expect(toggle).not_to_be_checked()
        expect(toggle).to_be_enabled()
        expect(page.get_by_role("button",name="Enable LAN access",exact=True)).to_have_count(0)
        page.unroute("**/api/dev-network")
        page.evaluate('()=>{state.devNetwork={url:"http://hearth.local/",ready:true};render();}')
        save_hostname=page.get_by_role("button",name="Save hostname",exact=True)
        expect(save_hostname).to_be_disabled()
        page.get_by_label("Local hostname",exact=True).fill("hearth-test")
        expect(save_hostname).to_be_enabled()
        page.get_by_label("Local hostname",exact=True).fill("hearth")
        expect(save_hostname).to_be_disabled()
        expect(page.get_by_role("button",name="Copy address",exact=True)).to_have_text("")
        expect(view).not_to_contain_text("HTTP is not encrypted")
        page.evaluate('()=>{delete state.devNetwork;render();}')
    click("Overview")
    click("Edit name")
    modal.get_by_role("heading", name="Server name & address").click()
    expect(modal).to_be_visible()
    page.mouse.click(2, 2)
    expect(modal).not_to_be_visible()
    click("Edit name")
    page.keyboard.press("Escape")
    expect(modal).not_to_be_visible()
    click("Edit name")
    expect(modal.get_by_role("button", name="Appearance", exact=True)).to_have_count(0)
    fill("Local hostname", "draft-house")
    page.once("dialog", lambda prompt: prompt.dismiss())
    page.mouse.click(2, 2)
    expect(modal).to_be_visible()
    page.once("dialog", lambda prompt: prompt.accept())
    page.keyboard.press("Escape")
    expect(modal).not_to_be_visible()
    click("Edit name")
    fill("Local hostname", "oak-house")
    click("Save name")
    expect(view).to_contain_text("oak-house.local")
    page.locator("#account").click()
    profile=page.locator("#account-popover")
    expect(profile).to_be_visible()
    expect(page.locator("#title")).to_have_text("Hill House")
    keep=profile.get_by_role("switch",name="Keep this session signed in")
    expect(keep).not_to_be_checked()
    keep.click()
    expect(keep).to_be_enabled()
    expect(keep).to_be_checked()
    page.keyboard.press("Escape")
    expect(profile).to_be_hidden()
    page.locator("#account").click()
    expect(keep).to_be_checked()
    keep.click()
    expect(keep).to_be_enabled()
    page.locator("#current-look").click()
    page.keyboard.press("Escape")
    expect(page.locator("#appearance")).not_to_be_visible()
    page.locator("#current-look").click()
    page.mouse.click(2, 2)
    expect(page.locator("#appearance")).not_to_be_visible()
    if not profile.is_visible():page.locator("#account").click()
    profile.get_by_role("button", name="Active sessions", exact=False).click()
    expect(modal.locator(".session-row")).to_have_count(1)
    expect(modal).to_contain_text("This session")
    expect(modal.get_by_label("Current password", exact=True)).to_have_count(0)
    expect(modal.get_by_role("button", name="Sign out", exact=True)).to_have_count(0)
    page.keyboard.press("Escape")
    other_key = page.evaluate("async password=>{const result=await request('login',{user:'alex',password});await refresh();return result.token;}", password)
    if not profile.is_visible():page.locator("#account").click()
    profile.get_by_role("button", name="Active sessions", exact=False).click()
    expect(modal.locator(".session-row")).to_have_count(2)
    expect(modal).to_contain_text("127.0.0.1")
    expect(modal).to_contain_text("This computer")
    expect(modal.get_by_label("Current password", exact=True)).to_have_count(0)
    modal.get_by_role("button", name="Sign out", exact=True).click()
    expect(modal.locator(".session-row")).to_have_count(1)
    assert page.evaluate("async key=>{const response=await fetch('/api/status',{method:'POST',headers:{Authorization:'Bearer '+key,'Content-Type':'application/json'},body:'{}'});return response.status;}", other_key) == 401
    page.keyboard.press("Escape")
    page.locator("#account").click()
    click("Change password")
    fill("Current password", password)
    password = secrets.token_hex(20)
    fill("New password", password)
    fill("Confirm new password", password)
    click("Save password")
    fill("Username", "alex")
    fill("Password", password)
    click("Sign in")
    click("Admin")
    click("Users & Spaces")
    timeout=page.get_by_role("combobox",name="Auto-logout")
    expect(timeout).to_contain_text("12 hours")
    timeout.click()
    expect(page.get_by_role("option")).to_have_count(5)
    page.get_by_role("option",name="2 hours",exact=True).click()
    click("Save auto-logout")
    expect(page.locator("#toast")).to_contain_text("Auto-logout saved")
    expect(timeout).to_contain_text("2 hours")
    click("Add user")
    fill("Username", "bea")
    member_password = secrets.token_hex(20)
    fill("New password", member_password)
    click("Create user")
    expect(view).to_contain_text("bea")
    click("New Space")
    fill("Space name", "Adults")
    click("Create Space")
    expect(view).to_contain_text("Adults")
    adults=view.locator(".line").filter(has_text="Adults")
    adults.get_by_role("button",name="Manage",exact=True).click()
    click("Edit Space")
    modal.get_by_role("combobox",name="Available in").click()
    page.get_by_role("option",name="Music",exact=True).click()
    page.keyboard.press("Escape")
    click("Save changes")
    expect(adults).to_contain_text("Photos")
    expect(adults).not_to_contain_text("Music")
    click("Performance")
    expect(view).to_contain_text("Current readings", timeout=20000)
    for name, message in [("1h", "1-minute"), ("24h", "10-minute"), ("30d", "4-hour")]:
        click(name)
        expect(view).to_contain_text(message)
    click("Storage")
    usage = view.locator('[data-section="originals-usage"]')
    expect(usage).to_contain_text("Updated")
    expect(usage.locator(".usage-ring")).to_have_count(2)
    expect(usage.locator(".usage-item").filter(has_text="Free space")).to_have_count(2)
    expect(usage.get_by_text("What counts toward usage?")).to_have_count(0)
    photos=usage.locator(".usage-item").filter(has_text="Photos")
    expect(photos).to_have_count(0)
    fixture = root / "Data" / "sample.jpg"
    fixture.parent.mkdir(exist_ok=True)
    fixture.write_bytes(bytes(4096))
    usage.get_by_role("button",name="Refresh usage").click()
    grouped=usage.locator(".usage-card").first.locator(".usage-item").filter(has_text="Other")
    expect(grouped).to_have_attribute("aria-label",re.compile("Photos, 4 KiB"))
    grouped.focus()
    expect(usage.locator(".usage-pop").first).to_contain_text("Photos")
    expect(usage.locator(".usage-pop").first).to_contain_text("4 KiB")
    expect(photos).to_have_count(0)
    fixture.unlink()
    page.set_viewport_size({"width":360,"height":820})
    assert usage.evaluate("u=>u.scrollWidth<=u.clientWidth+1")
    page.set_viewport_size({"width":1366,"height":900})
    usage.get_by_role("button",name="Refresh usage").click()
    expect(usage.locator(".usage-item").filter(has=page.locator("span",has_text="Photos"))).to_have_count(0)
    expect(usage.locator('.usage-item[aria-label*="Photos,"]')).to_have_count(0)
    expect(usage).to_contain_text("Updated")
    page.evaluate("""()=>{
      const test=storageChart("Test",[{name:"Photos",bytes:500},{name:"Videos",bytes:0}],{capacity:1000,available:500},null);
      test.id="test-chart";
      document.querySelector("#view").prepend(test);
    }""")
    chart=page.locator("#test-chart")
    expect(chart.locator("path")).to_have_count(2)
    expect(chart.locator("path").last).to_have_attribute("fill","#c5cbd2")
    chart.locator("svg").scroll_into_view_if_needed()
    box=chart.locator("svg").bounding_box()
    expect(chart.locator(".usage-item.inside").first).to_contain_text("50%")
    for pos,name in [(.73,"Photos"),(.27,"Free space")]:
        page.mouse.move(box["x"]+box["width"]*pos,box["y"]+box["height"]*.5)
        expect(chart.locator(".usage-center")).to_contain_text(name)
        expect(chart.locator(".usage-center")).to_contain_text("50%")
    chart.evaluate("""node=>{
        const part=storageChart("Test",[{name:"Photos",bytes:480},{name:"Music",bytes:10},
           {name:"Files",bytes:7},{name:"Misc",bytes:3},{name:"Videos",bytes:0}],
           {capacity:1000,available:500},null);
        part.id="test-chart";
        node.replaceWith(part);
    }""")
    expect(chart.locator("path")).to_have_count(4)
    expect(chart.locator(".usage-item").filter(has_text="Music")).to_contain_text("1%")
    chart.locator(".usage-item").filter(has_text="Other").hover()
    expect(chart.locator(".usage-pop")).to_contain_text("Files")
    expect(chart.locator(".usage-pop")).to_contain_text("Misc")
    expect(chart.locator(".usage-pop")).not_to_contain_text("Videos")
    chart.evaluate("node=>node.remove()")
    storage = view.locator('[data-section="storage-plan"]')
    expect(storage.locator(".storage-root")).to_have_count(2)
    for name in ["Originals","Library"]:
        expect(storage.get_by_role("combobox",name=name+" volume",exact=True)).to_be_visible()
        expect(storage.get_by_label(name+" folder",exact=True)).to_be_visible()
        storage.get_by_role("combobox",name=name+" volume",exact=True).click()
        page.get_by_role("listbox",name=name+" volume",exact=True).get_by_role("option",name="This computer",exact=True).click()
    originals = root.parent / "Originals"
    library = root.parent / "Library"
    storage.get_by_label("Originals folder", exact=True).fill(str(originals))
    storage.get_by_label("Library folder", exact=True).fill(str(library))
    storage.get_by_role("button", name="Save and move", exact=True).click()
    expect(storage.get_by_role("heading",name="App subfolders",exact=True)).to_have_count(0)
    expect(storage.get_by_label("Library folder", exact=True)).to_have_value(str(library.resolve()).lstrip("/"))
    assert (library / "hearth.sqlite").read_bytes().startswith(b"SQLite format 3")
    # System mount suggestions are hidden; arbitrary absolute folders remain editable.
    storage.get_by_role("combobox",name="Originals volume",exact=True).click()
    disk_options = page.get_by_role("listbox",name="Originals volume",exact=True).get_by_role("option").all_text_contents()
    page.keyboard.press("Escape")
    assert not any(path in value for value in disk_options for path in ["/System/Volumes", "/proc", "/sys/", "/Volumes/Recovery"])
    page.once("dialog", lambda prompt: prompt.dismiss())
    storage.get_by_role("button", name="Save and reset", exact=True).click()
    expect(storage.get_by_role("heading",name="App subfolders",exact=True)).to_have_count(0)
    volumes=view.locator('[data-section="connected-volumes"]')
    expect(volumes.get_by_role("heading",name="This computer",exact=True)).to_be_visible()
    expect(volumes.locator(".volume-graphic").first).to_be_visible()
    expect(volumes.locator(".volume-graphic").first).to_contain_text("Free")
    expect(volumes.locator(".volume-card").first).to_contain_text("Volume")
    expect(volumes.locator(".volume-card").first).to_contain_text("Available")
    expect(view.get_by_text("Pools & RAID",exact=True)).to_have_count(0)
    expect(view.get_by_text("File sharing",exact=True)).to_have_count(0)
    expect(view.get_by_role("button",name="Estimate capacity",exact=True)).to_have_count(0)
    click("Applications")
    for name in ["Files", "Notes", "People", "Events", "Tasks", "Mail"]:
        heading = page.get_by_role("heading", name=name, exact=True)
        card = page.locator(".catalog .block").filter(has=heading)
        card.get_by_text("Enable", exact=True).click()
        expect(card.get_by_text("Open", exact=True)).to_be_visible()

    notes = page.locator(".catalog .block").filter(has=page.get_by_role("heading", name="Notes", exact=True))
    notes.get_by_text("Settings", exact=True).click()
    expect(modal.get_by_label("Personal originals subfolder",exact=True)).to_have_value("Notes")
    expect(modal.get_by_role("button",name="Save folder",exact=True)).to_be_disabled()
    modal.get_by_label("Personal originals subfolder",exact=True).fill("Journal")
    modal.get_by_role("button",name="Save folder",exact=True).click()
    expect(modal).not_to_be_visible()
    notes.get_by_text("Settings",exact=True).click()
    expect(modal.get_by_label("Personal originals subfolder",exact=True)).to_have_value("Journal")
    expect(modal).to_contain_text(str(originals) + "/Journal")
    modal.get_by_role("combobox",name="Who can open this app?",exact=True).click()
    modal.get_by_role("option",name="Space · Adults",exact=True).click()
    click("Save access")
    expect(notes).to_contain_text("Space · Adults")
    click("Sketos")
    expect(page.locator(".launch")).to_have_count(6)
    click("Notes")
    check_household_ui(page, member_password)
    click("Shared Files")
    click("New note")
    fill("Title", "Family schedule")
    fill("Markdown", "Swim practice")
    click("Save")
    expect(view.get_by_role("button", name="Family schedule", exact=True)).to_be_visible()
    click("Personal")
    check_pending_saves(page)
    click("New note")
    fill("Title", "Garden")
    fill("Markdown", "# Seedlings\n<script>test()</script>")
    click("Save")
    open_row("Garden")
    click("Edit")
    fill("Markdown", "Second version")
    click("Save")
    open_row("Garden")
    modal.get_by_role("combobox",name="Version history",exact=True).click()
    modal.locator('[role="option"][data-value="1"]').click()
    expect(modal).to_contain_text("Seedlings")
    click("Restore as new version")
    open_row("Garden")
    expect(modal).to_contain_text("Version 3 of 3")
    page.evaluate("request('space-directory',{spaces:{op:'member',space:state.spaceDirectory.find(s=>s.name==='Adults').id,user:'bea',enabled:true}})")
    modal.get_by_text("Share with a household member").click()
    modal.get_by_label("Username", exact=True).fill("bea")
    expect(modal).to_contain_text("bea will have read access")
    click("Grant read access")
    expect(modal).to_contain_text("Read access granted to bea")
    click("Revoke")
    expect(modal).to_contain_text("Read access removed for bea")
    page.evaluate("request('space-directory',{spaces:{op:'member',space:state.spaceDirectory.find(s=>s.name==='Adults').id,user:'bea',enabled:false}})")
    page.set_viewport_size({"width": 360, "height": 820})
    assert modal.evaluate("e=>e.scrollWidth<=e.clientWidth+1")
    click("Close")
    assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
    page.set_viewport_size({"width": 1366, "height": 900})
    click("Files")
    click("Other files")
    click("New folder")
    fill("Folder name", "Trips")
    click("Create folder")
    view.get_by_role("button",name="Trips",exact=True).click()
    expect(view).to_contain_text("This folder is empty.")
    view.get_by_role("button",name="Everyone",exact=True).click()
    view.get_by_role("button",name="Files",exact=True).click()
    expect(view).to_contain_text("Family schedule.md")
    click("Personal")
    check_file_names(page)
    open_row("Garden")
    check_download(".md", b"# Seedlings")
    click("Close")
    click("Import file")
    blob = b"\x00abc\xff"
    modal.locator("input[type=file]").set_input_files(
        {"name": "test.bin", "mimeType": "application/octet-stream", "buffer": blob}
    )
    click("Save")
    open_row("test.bin")
    check_download(".bin", blob)
    click("Close")

    click("People")
    click("New contact")
    fill("Full name", "Taylor Hill")
    click("Save")
    open_row("Taylor Hill")
    check_download(".vcf", b"FN:Taylor Hill")
    click("Close")
    click("Events")
    click("New event")
    fill("Event name", "Garden day")
    fill("Date", "2027-04-17")
    click("Save")
    page.get_by_role("button", name="2027-04-17 · 1 event").click()
    expect(modal).to_contain_text("Garden day")
    click("Close")
    search = page.get_by_role("searchbox")
    search.fill("Not listed")
    expect(view).to_contain_text("1 hidden")
    page.get_by_role("button", name="2027-04-17 · 1 event").click()
    expect(modal).to_contain_text("including those hidden by search")
    click("Close")
    click("Clear filters")
    open_row("Garden day")
    check_download(".ics", b"20270417")
    click("Close")
    click("Tasks")
    check_task_access(page, member_password)
    click("New task")
    fill("Task", "Water plants")
    fill("Assign to username", "bea")
    click("Save")
    open_row("Water plants")
    click("Edit")
    fill("Assign to username", "")
    click("Save")
    open_row("Water plants")
    modal.get_by_role("combobox",name="Version history",exact=True).click()
    modal.locator('[role="option"][data-value="1"]').click()
    expect(modal).to_contain_text("Restoring keeps this task unassigned")
    click("Restore as new version")
    expect(page.locator(".item-row").filter(has_text="Water plants")).not_to_contain_text("Assigned to")
    open_row("Water plants")
    expect(modal).to_contain_text("Version 3 of 3")
    click("Complete")
    open_row("Water plants")
    check_download(".ics", b"STATUS:COMPLETED")
    click("Reopen")
    click("Mail")
    click("New draft")
    fill("Subject", "Local draft")
    fill("Message", "Do not send")
    click("Save")
    open_row("Local draft")
    check_download(".eml", b"X-Unsent: 1")
    click("Close")
    click("Import .eml")
    message = b"Subject: Archive test\r\n\r\nOriginal message"
    modal.locator("input[type=file]").set_input_files(
        {"name": "letter.eml", "mimeType": "message/rfc822", "buffer": message}
    )
    click("Import")
    open_row("Archive test")
    check_download(".eml", message)
    click("Close")
    click("Sketos")
    click("Admin")
    click("Backups")
    click("Back up household")
    click("Create local copy")
    click("Verify copy")
    expect(page.locator("#toast")).to_contain_text("Verified")
    click("Set up daily copies")
    click("Enable daily copies")
    click("Pause schedule")
    expect(view).to_contain_text("Set up daily copies")
    workspace, held = library, root.parent / "offline"
    workspace.rename(held)
    try:
        click("Overview")
        click("Refresh")
        expect(view).to_contain_text("Household ·")
        expect(view).to_contain_text("workspace is offline")
        expect(view.locator(".metrics")).to_contain_text("Workspace offline")
        click("Backups")
        expect(view).to_contain_text("Workspace offline")
        expect(page.get_by_role("button", name="Back up household")).to_have_count(0)
        click("Verify copy")
        expect(page.locator("#toast")).to_contain_text("Verified")
        click("Recovery guide")
        expect(modal).to_contain_text("restore-bundle")
        click("Close")
    finally:
        held.rename(workspace)
    click("Overview")
    click("Refresh")
    expect(view).to_contain_text("6 apps")
    click("Applications")
    for remaining in reversed(range(6)):
        page.get_by_text("Disable", exact=True).first.click()
        click("Disable for everyone")
        expect(page.locator(".catalog").get_by_text("Disable", exact=True)).to_have_count(remaining)
    notes.get_by_text("Settings", exact=True).click()
    click("Remove app")
    click("Remove and keep data")
    expect(notes).to_contain_text("Available")
    notes.get_by_text("Settings", exact=True).click()
    click("Install disabled")
    expect(notes).to_contain_text("Installed · Off")
    click("Overview")
    expect(view).to_contain_text("0 apps")
    expect(view).to_contain_text("6 installed but off")
    page.set_viewport_size({"width": 320, "height": 740})
    page.evaluate("document.documentElement.style.fontSize='24px'")
    expect(page.get_by_role("link", name="Sketos", exact=True)).to_be_visible()
    expect(page.locator("#app-toggle")).to_be_visible()
    assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
    click("Menu")
    click("Applications")
    expect(page.locator(".catalog .block")).to_have_count(9)
    click("Sketos")
    expect(view).to_have_text("Server not setup with Apps yet - contact the server admin.")
    page.go_back()
    expect(page.get_by_role("link", name="Sketos", exact=True)).to_be_visible()
    assert not errors, errors


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("server", type=Path)
    parser.add_argument("--browser", type=Path)
    parser.add_argument("--lan", action="store_true", help="Exercise HTTP on an insecure .local origin through the gateway")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory, sync_playwright() as pw:
        process = subprocess.Popen(
            [args.server.resolve(), "--init", "--data", Path(directory) / "core", "--port", "0"],
            stdout=subprocess.PIPE,
            env={**os.environ, "HEARTH_SMART": "0"},
            text=True,
        )
        try:
            process.stdout.readline()
            url = process.stdout.readline().strip()
            if not url.startswith("http://127.0.0.1:") or "#" in url:
                raise RuntimeError("Expected a plain loopback address")
            private = (Path(directory) / "core/setup-link").read_text().strip()
            assert private.startswith(url + "#")
            url = private
            gateway = None
            browser_args = ["--disable-gpu"]
            if args.lan:
                spec = importlib.util.spec_from_file_location("dev_lan", Path(__file__).with_name("dev-lan.py"))
                lan = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(lan)
                gateway = ThreadingHTTPServer(("127.0.0.1", 0), lan.handler("temporary", 0, "test-token"))
                authority = "hearth.local:" + str(gateway.server_port)
                gateway.RequestHandlerClass = lan.handler(authority, urlsplit(url).port, "test-token")
                threading.Thread(target=gateway.serve_forever, daemon=True).start()
                url = "http://" + authority + "/#" + urlsplit(url).fragment
                browser_args += ["--host-resolver-rules=MAP hearth.local 127.0.0.1", "--no-proxy-server"]
            browser = pw.chromium.launch(executable_path=args.browser, args=browser_args)
            try:
                page = browser.new_page(locale="en-US")
                exercise(page, url, Path(directory) / "core")
                if args.lan:
                    assert not page.evaluate("isSecureContext"), "Test must use an insecure HTTP origin"
            finally:
                browser.close()
                if gateway:
                    gateway.shutdown()
                    gateway.server_close()
        finally:
            process.terminate()
            process.wait(timeout=10)
    print("Console setup, monitoring, storage, apps, downloads, recovery copy and disable passed.")


if __name__ == "__main__":
    main()
