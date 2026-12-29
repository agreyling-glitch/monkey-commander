// Run from the checkout with Node, Playwright, Microsoft Edge and the Rust build tools.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

process.chdir(path.resolve(__dirname, '..'));
const read = file => fs.readFileSync(path.join(__dirname, file), 'utf8');
const work = 'target/guide';
const name = 'Monkey-Commander-User-Guide';
const html = work + '/' + name + '.html';
const pdf = work + '/' + name + '.pdf';

function standalone() {
    fs.mkdirSync(work, { recursive: true });
    const json = work + '/chapters.json';
    // A renamed test filter must never silently reuse an older export.
    if (fs.existsSync(json)) fs.unlinkSync(json);
    execFileSync('cargo', ['test', '--locked', '--offline', '--bin', 'monkey-commander',
        'app::manual::tests::export_guide_chapters', '--', '--ignored', '--exact'], { stdio: 'inherit' });
    const docs = JSON.parse(fs.readFileSync(json, 'utf8'));
    const asset = file => {
        if (!/^images\/[\w.-]+\.(png|jpg|jpeg)$/.test(file)) throw Error('Invalid image ' + file);
        const mime = file.endsWith('.png') ? 'png' : 'jpeg';
        return 'data:image/' + mime + ';base64,' +
            fs.readFileSync(path.join(__dirname, file)).toString('base64') + '#' + file;
    };
    const pictures = {};
    for (const doc of docs) {
        for (const [, file] of doc.html.matchAll(/<img src="([^"]+)"/g)) pictures[file] ??= asset(file);
    }
    const data = JSON.stringify({docs, pictures}).replaceAll('<', '\\u003c');
    const css = read('guide.css').replace('images/sunset.png', () => asset('images/sunset.png'));
    const scripts = '<!-- ' + read('vendor/LICENSE') + ' -->\n' +
        '<script type="application/json" id="offline-guide">' + data + '</script>\n' +
        '<script>' + read('vendor/page-flip.browser.js') + '</script>\n' +
        '<script>' + read('guide.js') + '</script>\n';
    const page = read('index.html')
        .replace('<link rel="stylesheet" href="guide.css">', () => '<style>' + css + '</style>')
        .replace(/<script defer src="(?:flip|guide)\.js"><\/script>/g, '')
        .replace('<button id="edit"', '<button hidden id="edit"')
        .replace('</body>', () => scripts + '</body>');
    fs.writeFileSync(html, page);
    return { chapters: docs.length, images: docs.reduce((n, d) => n + (d.html.match(/<img /g) || []).length, 0) };
}

// PDF viewers count the front cover as page 1. Keep topic links independent of
// the printed folios, which start on the following contents page.
function updateWebsite({pages, sections}) {
    const file = 'website/index.html';
    const source = fs.readFileSync(file, 'utf8');
    const updated = source.replace(/(<span id="pdf-pages">)\d+/, (_, prefix) => prefix + pages)
        .replace(/data-section="([^"]+)" href="downloads\/Monkey-Commander-User-Guide\.pdf#page=\d+"/g,
            (link, title) => {
                const matches = sections.filter(s => s.title === title.replaceAll('&amp;', '&'));
                if (matches.length !== 1) throw Error('Missing or ambiguous guide section: ' + title);
                return link.replace(/#page=\d+/, '#page=' + matches[0].page);
            });
    if (updated !== source) fs.writeFileSync(file, updated);
}

async function exportGuide() {
    const expected = standalone();
    const browser = await chromium.launch({ channel: 'msedge' });
    try {
        const page = await browser.newPage({ viewport: { width: 1440, height: 960 }, offline: true });
        const errors = [];
        page.on('pageerror', e => errors.push(e.message));
        page.on('requestfailed', r => errors.push(r.url().slice(0, 120)));
        await page.goto(pathToFileURL(html).href);
        const info = await page.evaluate(async () => {
            await document.fonts.ready;
            const print = document.querySelector('#printBook');
            const images = [...print.querySelectorAll('img')];
            await Promise.all(images.map(img => img.decode()));
            const sections = chapters.flatMap(c => c.sections.map(s =>
                ({ chapter: c.file, title: s.title, page: s.page + 1 })));
            return {
                chapters: chapters.length, images: images.length, pages: print.children.length, sections,
                missing: [...print.querySelectorAll('a[href^="#"]')].filter(a =>
                    !document.getElementById(a.hash.slice(1))).map(a => a.textContent)
            };
        });
        if (errors.length || info.missing.length || info.chapters !== expected.chapters ||
            info.images !== expected.images || !info.images)
            throw Error(JSON.stringify({errors, missing: info.missing, expected, loaded: info.chapters, images: info.images}));
        await page.pdf({ path: pdf, printBackground: true, preferCSSPageSize: true, tagged: true });
        for (let size = 14; size <= 24; size++) {
            if (size === 17) continue; // Already checked before printing.
            const count = await page.evaluate(px => {
                resizeText(px);
                if (readingSize !== px) throw Error('Could not resize guide');
                return document.querySelectorAll('#printBook img').length;
            }, size);
            if (count !== expected.images) throw Error('Missing illustration at ' + size + ' px');
        }
        fs.writeFileSync(work + '/pages.json', JSON.stringify(info, null, 2));
        console.log(info.chapters, 'chapters,', info.pages, 'pages,', info.images, 'illustrations');
        for (const file of [html, pdf]) {
            if (fs.statSync(file).size > 25 * 1024 * 1024) throw Error('Static file too large: ' + file);
        }
        updateWebsite(info);
        for (const dir of ['output/pdf', 'release', 'website/downloads']) {
            fs.mkdirSync(dir, {recursive:true});
            for (const file of [html, pdf]) fs.copyFileSync(file, path.join(dir, path.basename(file)));
        }
    } finally {
        await browser.close();
    }
}
exportGuide().catch(error => { console.error(error); process.exitCode = 1; });
