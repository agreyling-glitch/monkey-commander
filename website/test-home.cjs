// Run against a local Wrangler preview of the staged site.
const assert = require('node:assert/strict');
const { createHash } = require('node:crypto');
const { readFile } = require('node:fs/promises');
const { join } = require('node:path');
const { chromium } = require('playwright');

const base = 'http://127.0.0.1:8787/';

async function check(page) {
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    const manifest = await page.request.get(base + 'downloads/version.json', { maxRedirects: 0 });
    assert.equal(manifest.status(), 200);
    const { version } = await manifest.json();
    assert.match(version, /^\d+\.\d+\.\d+$/);
    const [major, minor] = version.split('.').map(Number);
    const hasLinux = major > 0 || minor >= 18;
    const packages = [
        { hash: 'download', panel: 'msi', file: 'monkey-commander-windows-x64.msi' },
        { hash: 'portable', panel: 'zip', file: 'monkey-commander-windows-x64.zip' }
    ];
    if (hasLinux) {
        packages.push({ hash: 'linux', panel: 'linux', file: 'monkey-commander-linux-x86_64.tar.gz' });
    }
    const files = packages.flatMap(({ file }) => [file, file + '.sha256']);
    await page.route('**/*', async route => {
        const url = route.request().url();
        if (!url.startsWith(base)) return route.abort();
        const file = files.find(name => url === base + 'downloads/' + name);
        if (!file) return route.continue();
        // Check the actual Worker redirect, then substitute the local package without contacting R2.
        const redirect = await route.fetch({ maxRedirects: 0 });
        assert.equal(redirect.status(), 302, file);
        assert.equal(redirect.headers().location, 'https://downloads.monkeytactics.com/monkey-commander/v' + version + '/' + file);
        return route.fulfill({
            path: join(__dirname, 'downloads', file),
            headers: { 'Content-Disposition': 'attachment; filename="' + file + '"' }
        });
    });
    await page.goto(base);
    const find = selector => page.locator(selector);
    await find('.mc-tabstrip button').first().waitFor();
    const issues = await page.evaluate(() => {
        const ids = [...document.querySelectorAll('[id]')].map(node => node.id);
        const missing = [...document.querySelectorAll('a[href^="#"], [aria-controls]')]
            .map(node => node.getAttribute('aria-controls') || node.hash.slice(1))
            .filter(id => !ids.includes(id));
        return missing.concat(ids.filter((id, i) => ids.indexOf(id) !== i));
    });
    assert.deepEqual(issues, []);

    for (const id of ['features', 'whats-new']) {
        await find('#navigation a[href="#' + id + '"]').click();
        const buttons = find('#' + id + ' .mc-tabstrip button');
        await buttons.first().waitFor();
        assert.equal(await buttons.count(), 5);
        for (const button of await buttons.all()) {
            await button.click();
            const panel = find('#' + await button.getAttribute('aria-controls'));
            await panel.locator('img').evaluate(img => img.decode());
            assert(await panel.locator('img').isVisible());
            await panel.locator('.mc-photo').click();
            await find('dialog[open]').waitFor();
            await page.keyboard.press('Escape');
            const dest = await panel.locator('.mc-link').getAttribute('href');
            await panel.locator('.mc-link').click();
            await find(dest).waitFor();
            await page.goBack();
            await panel.waitFor();
        }
    }

    await page.goto(base + '#quick-start');
    await find('#topic-query').fill('Lynx archive');
    await find('#topics a[href="#lynx"]').click();
    await find('#lynx .mc-back').click();
    await find('#quick-start').waitFor();
    assert.equal(await find('#topic-query').inputValue(), 'Lynx archive');
    await page.goto(base + '#disk-images');
    await find('#disk-images').waitFor();
    await page.goto(base + '#in-development');
    await find('#whats-new').waitFor();
    if (hasLinux) {
        assert.equal(await find('#release-heading').innerText(), 'What’s new in ' + version);
        assert.equal((await find('.mc-foot-first').textContent()).trim(), 'New in ' + version);
        assert.match(await find('#whats-new > .mc-sub').first().innerText(), /Linux x86-64/);
        for (const [id, detail] of [
            ['install', 'Linux x86-64'],
            ['connect', 'Scan again'],
            ['live-profiles', 'Performance diagnostics'],
            ['quick-commands', 'Wait for READY']
        ]) {
            await find('#whats-new a[href="#' + id + '"]').click();
            await find('#' + id).filter({ hasText: detail }).waitFor();
            await page.goBack();
            await find('#whats-new').waitFor();
        }
    }

    assert.equal(await find('#download .mc-option').count(), packages.length);
    for (const [index, { hash, panel, file }] of packages.entries()) {
        await find('.mc-brand').click();
        await find('.mc-landscape a[href="#' + hash + '"]').click();
        const details = find('#package-' + panel);
        const button = find('[aria-controls="package-' + panel + '"]');
        await details.waitFor();
        assert.equal(await button.getAttribute('aria-pressed'), 'true');
        if (hasLinux) {
            const note = find('#download p').filter({ hasText: 'REU and GeoRAM' });
            assert.equal(await note.isVisible(), panel === 'linux');
            if (panel === 'linux') {
                assert.match(await note.innerText(), /Ultimate storage.*Windows.*SMB share.*saved backups/);
                await note.locator('a[href="#expansion-memory"]').click();
                await find('#expansion-memory').filter({ hasText: 'Ultimate storage…' }).waitFor();
                await page.goBack();
                await details.waitFor();
            }
        }
        const downloadFile = async name => {
            // Edge bypasses Playwright routing for links with the download attribute.
            // Exercise the attachment header that triggers a cross-origin R2 download.
            const link = details.locator('a[href="downloads/' + name + '"]');
            assert.notEqual(await link.getAttribute('download'), null);
            await link.evaluate(a => a.removeAttribute('download'));
            const [download] = await Promise.all([
                page.waitForEvent('download'), link.click()
            ]);
            assert.equal(download.suggestedFilename(), name);
            return readFile(await download.path());
        };
        const bytes = await downloadFile(file);
        assert(bytes.length > 0);
        assert.equal(await button.locator('[data-size]').innerText(), (bytes.length / 1048576).toFixed(1) + ' MiB');
        const digest = createHash('sha256').update(bytes).digest('hex');
        assert.equal(digest, await details.locator('[data-digest]').innerText());
        assert.equal((await downloadFile(file + '.sha256')).toString().trim(), digest + '  ' + file);
        await button.press('ArrowRight');
        const next = packages[(index + 1) % packages.length];
        assert.equal(page.url(), base + '#' + next.hash);
        assert(await find('#package-' + next.panel).isVisible());
    }

    await page.goto(base + '?installed=' + (hasLinux ? '0.17.0' : version) + '#download');
    await find('#package-msi').waitFor();
    const message = hasLinux ? 'Monkey Commander ' + version + ' is available' : "You're up to date";
    await find('#update-status').filter({ hasText: message }).waitFor();

    await page.setViewportSize({ width: 320, height: 760 });
    await page.goto(base + '#' + packages.at(-1).hash);
    await find('#package-' + packages.at(-1).panel).waitFor();
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await find('.mc-menu').click();
    assert.equal(await find('.mc-menu svg:visible').count(), 1);
    await find('#navigation a[href="#features"]').click();
    await find('#features').waitFor();
    assert.equal(await find('.mc-menu svg:visible').count(), 1);
    assert(await find('#navigation').isHidden());
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await checkPrivacy(page);
    await checkAssembly64(page);
    assert.deepEqual(errors, []);
}

async function checkAssembly64(page) {
    const official = 'a[href="https://hackerswithstyle.se/assembly/"]';
    await page.goto(base + '#assembly');
    assert(await page.locator('#assembly ' + official).isVisible());
    await page.locator('#assembly a[href$="#assembly64"]').filter({ hasText: 'content notice' }).click();
    const notice = page.locator('details#assembly64[open]');
    await notice.waitFor();
    assert(await notice.locator(official).isVisible());
    assert.match(await notice.innerText(), /Copyright and other intellectual property rights/);
    await notice.locator('a[href$="#assembly64"]').click();
    await page.locator('h3#assembly64').waitFor();
    assert(await page.locator('#online ' + official).isVisible());
    await page.locator('#online a[href$="#assembly64"]').click();
    await notice.waitFor();
    await notice.locator('a[href$="#assembly"]').click();
    await page.locator('#assembly').waitFor();
}

async function checkPrivacy(page) {
    for (const path of ['', 'changelog', 'third-party-notices', 'privacy']) {
        const response = await page.goto(base + path);
        assert.equal(response.status(), 200, path);
        const links = page.locator('#site-footer .mt-foot-privacy, #site-footer nav[aria-label="Legal"] a:text-is("Privacy")');
        const targets = await links.evaluateAll(nodes => nodes.map(a => a.href.replace(/\.html$/, '')));
        assert.deepEqual(targets, [base + 'privacy', base + 'privacy'], path);
        if (!path) {
            await links.last().click();
            await page.locator('main h1:text-is("Privacy policy")').waitFor();
        }
    }
    assert.equal(await page.locator('link[rel=canonical]').getAttribute('href'), 'https://commander.monkeytactics.com/privacy');
    const sections = page.locator('main article section');
    const anchors = await page.locator('main nav a').evaluateAll(nodes => nodes.map(a => a.hash));
    assert(anchors.includes('#contact'));
    assert.deepEqual(anchors, await sections.evaluateAll(nodes => nodes.map(s => '#' + s.id)));
    for (const width of [320, 768, 1280]) {
        await page.setViewportSize({ width, height: 800 });
        assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'Privacy page at ' + width);
    }
}

(async () => {
    const browser = await chromium.launch({ channel: 'msedge' });
    try {
        await check(await browser.newPage());
        console.log('Homepage tours, guide, downloads, mobile navigation, privacy and Assembly64 links passed.');
    } finally {
        await browser.close();
    }
})().catch(error => {
    console.error(error);
    process.exitCode = 1;
});
