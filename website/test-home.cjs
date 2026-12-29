// Run against the local Wrangler preview after preparing the website downloads.
const assert = require('node:assert/strict');
const { createHash } = require('node:crypto');
const { readFile } = require('node:fs/promises');
const { chromium } = require('playwright');

const base = 'http://127.0.0.1:8787/';

async function check(page) {
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('**/*', route => route.request().url().startsWith(base) ? route.continue() : route.abort());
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

    for (const ext of ['msi', 'zip']) {
        await find('.mc-brand').click();
        await find('.mc-landscape ' + (ext === 'msi' ? '.mc-primary' : '.mc-outline')).click();
        const panel = find('#package-' + ext);
        const [download] = await Promise.all([
            page.waitForEvent('download'), panel.locator('a.mc-primary').click()
        ]);
        const bytes = await readFile(await download.path());
        assert.equal(download.suggestedFilename(), 'monkey-commander-windows-x64.' + ext);
        assert(bytes.length <= 25 * 1024 * 1024);
        assert.equal(createHash('sha256').update(bytes).digest('hex'), await panel.locator('[data-digest]').innerText());
    }

    await page.setViewportSize({ width: 320, height: 760 });
    await find('.mc-menu').click();
    assert.equal(await find('.mc-menu svg:visible').count(), 1);
    await find('#navigation a[href="#features"]').click();
    await find('#features').waitFor();
    assert.equal(await find('.mc-menu svg:visible').count(), 1);
    assert(await find('#navigation').isHidden());
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.deepEqual(errors, []);
}

(async () => {
    const browser = await chromium.launch({ channel: 'msedge' });
    try {
        await check(await browser.newPage());
        console.log('Homepage tours, guide, downloads and mobile navigation passed.');
    } finally {
        await browser.close();
    }
})().catch(error => {
    console.error(error);
    process.exitCode = 1;
});
