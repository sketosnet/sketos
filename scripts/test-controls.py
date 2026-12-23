"""Exercise shared control interaction without network access or native authorization."""
import argparse
from pathlib import Path
from playwright.sync_api import expect, sync_playwright

parser = argparse.ArgumentParser()
parser.add_argument("--browser", type=Path)
args = parser.parse_args()
root = Path(__file__).resolve().parent.parent
with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=args.browser)
    page = browser.new_page(viewport={"width": 900, "height": 700})
    page.set_content('<main style="padding:32px;max-width:650px"><form id="test"></form><p id="error"></p></main>')
    page.add_style_tag(path=root / "web/style.css")
    page.add_script_tag(path=root / "web/controls.js")
    page.evaluate('''()=>{
      UIControls.configure({onError:error=>document.querySelector("#error").textContent=error.message});
      const form=document.querySelector("form");
      UIControls.field(form,"Folder","folder","Sketos");
      const options=[{label:"This computer",value:"/"},{label:"Vault · Network",value:"/Volumes/Vault"},{label:"Offline",value:"offline",disabled:true}];
      const disk=UIControls.select({label:"Originals volume",name:"disk",value:"/",options});form.append(disk.element);
      const many=UIControls.multiSelect({label:"Folders",name:"folders",value:["notes"],options:[{label:"Notes",value:"notes"},{label:"Music",value:"music"},{label:"Pictures",value:"pictures"}]});form.append(many.element);
      const toggle=UIControls.toggle({label:"LAN access",onChange:()=>Promise.reject(Error("Cancelled"))});form.append(toggle.element);
    }''')
    disk = page.get_by_role("combobox", name="Originals volume")
    disk.focus()
    disk.press("ArrowDown")
    disk.press("End")
    disk.press("Escape")
    expect(disk).to_contain_text("This computer")
    disk.press("v")
    disk.press("Enter")
    expect(disk).to_contain_text("Vault · Network")
    disk.click()
    menu=page.get_by_role("listbox",name="Originals volume")
    assert abs(menu.bounding_box()["x"]-disk.bounding_box()["x"])<=1
    page.get_by_label("Folder",exact=True).click()
    expect(menu).not_to_be_visible()
    many=page.get_by_role("combobox",name="Folders",exact=True)
    many.click()
    menu=page.get_by_role("listbox",name="Folders",exact=True)
    menu.get_by_role("option",name="Music",exact=True).click()
    expect(menu.get_by_role("option",name="Notes",exact=True)).to_have_attribute("aria-selected","true")
    expect(menu.get_by_role("option",name="Music",exact=True)).to_have_attribute("aria-selected","true")
    page.keyboard.press("Escape")
    assert page.evaluate('Array.from(new FormData(document.querySelector("form")).getAll("folders"))') == ["notes","music"]
    toggle=page.get_by_role("switch",name="LAN access",exact=True)
    toggle.press("Space")
    expect(toggle).not_to_be_checked()
    expect(page.locator("#error")).to_have_text("Cancelled")
    page.set_viewport_size({"width": 320, "height": 700})
    disk.click()
    bounds=page.get_by_role("listbox",name="Originals volume").bounding_box()
    assert bounds["x"]>=0 and bounds["x"]+bounds["width"]<=320
    browser.close()
print("Shared select keyboard, multi-select, toggle cancellation, and popup alignment passed.")
