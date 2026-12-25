"""Exercise native Chromium file and directory drops on a disposable signed-in server."""
import argparse
import base64
from collections import Counter
import os
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.parse import unquote, urlsplit

from playwright.sync_api import expect, sync_playwright


def check_uploads(page, base, core):
    dialog = page.locator('#dialog')
    queue = dialog.locator('.drop-queue')
    rows = queue.locator('li')
    cdp = page.context.new_cdp_session(page)

    def click(name):
        page.get_by_role('button', name=name, exact=True).click()

    def fixture(path, content):
        file = base / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(content)
        return file

    def photo(path, color):
        data = page.evaluate("""([color, type]) => {
            const canvas = document.createElement('canvas'), ctx = canvas.getContext('2d');
            ctx.fillStyle = color;
            ctx.fillRect(0, 0, canvas.width, canvas.height);
            return canvas.toDataURL(type).split(',')[1];
        }""", [color, 'image/png' if path.endswith('.png') else 'image/jpeg'])
        return fixture(path, base64.b64decode(data))

    def drop(*sources):
        # DataTransfer constructed by page JS lacks native directory entries.
        # Chromium resolves only these test paths into real file-system entries.
        target = queue.locator('.drop-target strong')
        target.hover()
        box = target.bounding_box()
        data = dict(items=[], files=[str(path) for path in sources], dragOperationsMask=1)
        for event in ['dragEnter', 'dragOver', 'drop']:
            cdp.send('Input.dispatchDragEvent', dict(type=event, data=data,
                     x=box['x'] + box['width'] / 2, y=box['y'] + box['height'] / 2))

    def submit(label):
        dialog.get_by_role('button', name=label, exact=True).click()
        expect(dialog).to_be_hidden(timeout=60000)

    # Photos should reject documents both alone and among supported media.
    first = photo('Left/camera.jpg', 'red')
    second = photo('Right/camera.jpg', 'blue')
    nested = photo('Winter/Day 2/Snow.png', 'white')
    removed = photo('Remove me.jpg', 'purple')
    skipped = fixture('Winter/Notes.pdf', b'not a photo')
    private = fixture('Private.txt', b'never send this to Photos or Files')
    sent = []

    def record(request):
        path = unquote(urlsplit(request.url).path)
        if path.startswith(('/photos-api/chunks/', '/photos-api/upload/')):
            sent.append(path.rsplit('/', 1)[-1])

    page.on('request', record)
    page.get_by_role('link', name='Photos', exact=True).click()
    click('Photos menu')
    click('Upload')
    # The folder picker and a later drop feed the same selection.
    queue.get_by_role('combobox', name='Upload from').click()
    page.get_by_role('option', name='Folder and subfolders').click()
    queue.locator('input[type=file]').set_input_files(base / 'Winter')
    expect(rows).to_have_count(1)
    expect(queue.locator('.drop-errors')).to_contain_text('use the Files app')
    drop(first)
    expect(rows).to_have_count(2)
    click('Clear selection')
    queue.get_by_role('combobox', name='Upload from').click()
    page.get_by_role('option', name='Files', exact=True).click()
    drop(private)
    expect(rows).to_have_count(0)
    expect(dialog).to_contain_text(re.compile(r'Files app', re.I))
    drop(first)
    expect(rows).to_have_count(1)
    drop(second, base / 'Winter')
    expect(rows).to_have_count(3)
    expect(rows.filter(has_text='camera.jpg')).to_have_count(2)
    expect(queue).to_contain_text('Winter/Day 2/Snow.png')
    expect(queue.locator('.drop-status')).to_have_text('3 selected · 2 ignored')
    expect(queue.locator('.drop-errors')).to_contain_text('Winter/Notes.pdf')
    expect(dialog).to_contain_text(re.compile(r'Files app', re.I))
    dialog.locator('input[type=file]').set_input_files(removed)
    expect(rows).to_have_count(4)
    click('Remove Remove me.jpg')
    expect(rows).to_have_count(3)
    queue.locator('.drop-list').scroll_into_view_if_needed()
    expect(queue.locator('.drop-preview canvas')).to_have_count(3)
    colors = queue.locator('.drop-preview canvas').evaluate_all("""nodes => nodes.map(c =>
        Array.from(c.getContext('2d').getImageData(40,40,1,1).data)
    )""")
    assert colors[0][0] > 240 and colors[1][2] > 240, colors
    assert not sent, sent
    submit('Upload')
    assert Counter(sent) == Counter([first.name, second.name, nested.name]), sent
    expect(page.locator('.photo-card')).to_have_count(3)
    originals = core / 'Data' / 'Photos'
    stored = [p.read_bytes() for p in originals.rglob('*') if p.is_file()]
    for source in [first, second, nested]:
        assert source.read_bytes() in stored, source
    for source in [private, skipped, removed]:
        assert source.read_bytes() not in stored, source

    # Switching to Everyone closes the pane. The resulting blur must not
    # undo the choice or make the three private uploads look shared.
    click('Photos menu')
    spaces = dialog.get_by_role('combobox', name='Space', exact=True)
    expect(spaces).to_contain_text('All accessible photos')
    spaces.click()
    page.get_by_role('option', name='Everyone', exact=True).click()
    expect(dialog).to_be_hidden()
    expect(page.locator('.photo-card')).to_have_count(0)
    click('Photos menu')
    expect(spaces).to_contain_text('Everyone')
    dialog.get_by_role('button', name='Photos', exact=True).click()
    expect(page.locator('.photo-card')).to_have_count(3)

    # Files in a Space preserves nested paths and reads every directory batch.
    page.goto('/apps/files')
    click('Add file')
    for i in range(103):
        fixture(f'Batch/{i:03}.txt', str(i).encode())
    extra = fixture('after.txt', b'next drop')
    drop(base / 'Batch')
    drop(extra)
    expect(rows).to_have_count(104)
    expect(queue).to_contain_text('after.txt')
    click('Clear selection')
    expect(rows).to_have_count(0)
    note = fixture('note.txt', b'root')
    inner = fixture('Project/Week 2/note.txt', b'nested')
    table = fixture('Project/stats.csv', b'x,y\n1,2')
    drop(note)
    drop(base / 'Project')
    drop(removed)
    expect(rows).to_have_count(4)
    click('Remove Remove me.jpg')
    submit('Upload')
    saved = page.evaluate("""async () => {
        const {token} = await request('launch', {app:'files'});
        const call = fields => request('spaces', {spaces:fields}, token);
        const {items} = await call({op:'list'});
        const files = {};
        for (const {id, path, folder} of items) {
            if (!folder) files[path] = (await call({op:'read', id})).body;
        }
        return files;
    }""")
    assert {name: base64.b64decode(body) for name, body in saved.items()} == {
        path.relative_to(base).as_posix(): path.read_bytes() for path in [note, inner, table]
    }, list(saved)

    # Personal imports combine picker and drop batches, including identical names.
    click('Other files')
    click('Personal')
    expect(page.locator('.item-row')).to_have_count(0)
    click('Import file')
    one = fixture('A/same.txt', b'one')
    two = fixture('B/same.txt', b'two')
    dialog.locator('input[type=file]').set_input_files(one)
    drop(two)
    drop(table, extra)
    expect(rows).to_have_count(4)
    click('Remove after.txt')
    expect(rows).to_have_count(3)
    submit('Save')
    items = page.locator('.item-row')
    expect(items).to_have_count(3)
    assert sorted(items.locator('.info b').all_text_contents()) == ['same (2).txt', 'same.txt', 'stats.csv']
    downloads = []
    for item in items.all():
        item.click()
        with page.expect_download() as download:
            dialog.get_by_role('button', name='Download', exact=True).click()
        downloads.append(download.value.path().read_bytes())
        click('Close')
    assert Counter(downloads) == Counter(p.read_bytes() for p in [one, two, table])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('server', type=Path)
    parser.add_argument('--browser', default=os.getenv('TEST_BROWSER'))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='sketos-drops-') as directory, sync_playwright() as pw:
        base = Path(directory)
        core = base / 'core'
        env = {k: v for k, v in os.environ.items() if not k.startswith('HEARTH_')}
        env['HEARTH_DEV_ASSETS'] = os.getenv('HEARTH_DEV_ASSETS', '0')
        env['HEARTH_SMART'] = '0'
        server = subprocess.Popen([args.server.resolve(), '--init', '--data', core, '--port', '0'],
                                  stdout=subprocess.PIPE, text=True, env=env)
        browser = None
        try:
            server.stdout.readline()
            origin = server.stdout.readline().strip().rstrip('/')
            assert origin.startswith('http://127.0.0.1:')
            browser = pw.chromium.launch(executable_path=args.browser)
            page = browser.new_page(base_url=origin)
            page.route('**/*', lambda route: route.continue_() if route.request.url.startswith(origin + '/') else route.abort())
            page.set_default_timeout(15000)
            errors = []
            page.on('pageerror', lambda error: errors.append(str(error)))
            page.goto((core / 'setup-link').read_text().strip())
            page.get_by_label('Server name', exact=True).fill('Uploads test')
            page.get_by_label('Administrator username', exact=True).fill('alex')
            page.get_by_label('New password', exact=True).fill('disposable upload password')
            page.get_by_role('button', name='Create server', exact=True).click()
            expect(page.locator('#username')).to_have_text('alex')
            page.evaluate("""async () => {
                for (const app of ['files','photos']) await request('set-app', {app, enabled:true});
                await refresh();
            }""")
            check_uploads(page, base, core)
            assert not errors, errors
        finally:
            if browser:
                browser.close()
            server.terminate()
            server.wait(timeout=10)
            server.stdout.close()
    print('Photos and Files drop queues, folder paths, ignored documents, removals and contents passed.')


if __name__ == '__main__':
    main()
