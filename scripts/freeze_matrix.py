"""Pair the strict live pilot with cold reloads of its own game snapshots."""
import argparse
import csv
import hashlib
import html
import json
import re
import shutil
from collections import defaultdict, Counter
from pathlib import Path

from freeze_results import assess, category


def collect(roots, names):
    runs = defaultdict(list)
    for root in roots:
        for f in sorted(root.glob('*/result.json')):
            r = json.loads(f.read_text(encoding='utf8'))
            i = r['index']
            if not 1 <= i <= len(names) or not r.get('strict') or names[i-1] != r['name']:
                raise ValueError(f'Unexpected test {f}')
            if runs[i] and runs[i][0][0]['sha256'] != r['sha256']:
                raise ValueError(f'PRG changed at {f}')
            runs[i].append((r, f.parent))
    return runs


def stage(live, dest):
    # Prefer a checked live restore. Still submit rejected slots to cold
    # preflight, which has different requirements from live comparison.
    count = 0
    for i, attempts in sorted(live.items()):
        for r, folder in sorted(attempts, key=lambda t: assess(t[0])[0] != 'Strict pass'):
            source = folder/'candidate.mfreeze'
            if not source.is_file() or assess(r)[0] == 'Harness error':
                continue
            digest(r, folder)
            key = r['sha256']
            if len(key) != 64 or any(c not in '0123456789abcdef' for c in key):
                raise ValueError('Invalid PRG fingerprint')
            out = dest/key/source.name
            out.parent.mkdir(exist_ok=True, parents=True)
            if out.exists() and out.read_bytes() != source.read_bytes():
                raise ValueError(f'Different candidate already staged for {i}. Use a fresh folder.')
            shutil.copyfile(source, out)
            count += 1
            break
    print(count, 'fresh game candidates staged')


def explain(r, folder):
    verdict, reason = assess(r)
    if verdict not in ('Activity lost', 'BASIC detected') or 'during resume' not in reason:
        return verdict, reason
    # Diagnostic only. A matching low byte does not establish that the
    # CPU was interrupted in this call and must never trigger a repair.
    capture = re.search(r'Capture PC=([0-9A-Fa-f]{4}) SP=([0-9A-Fa-f]{2})', r.get('trace', ''))
    path = folder/'image.mfreeze'
    if not capture or not path.is_file():
        return verdict, reason
    data = path.read_bytes()
    pc, sp = (int(x, 16) for x in capture.groups())
    if data[:8] != b'MFREEZE\x08' or len(data) < 65560 or data[9] != sp:
        return verdict, reason
    ram = data[24:65560]
    ret = sum(ram[256 + ((sp+i) & 255)] << shift for i, shift in [(1, 0), (2, 8)])
    if ret >= 2 and ram[ret-2] == 0x20 and ram[ret-1] == pc & 255 and ram[ret] != pc >> 8:
        target = int.from_bytes(ram[ret-1:ret+1], 'little')
        reason += (f'. Possible interrupted call. Stack points to JSR ${target:04X} '
                   f'at ${ret-2:04X}, captured PC ${pc:04X}.')
    return verdict, reason


def summarize(attempts):
    valid = [(v, s) for v, s in attempts if v != 'Harness error'] or attempts
    statuses = set(v for v, _ in valid)
    verdict = valid[0][0] if len(statuses) == 1 else 'Mixed'
    return verdict, ' / '.join(dict.fromkeys(s for _, s in valid))


def digest(r, folder):
    path = folder/'candidate.mfreeze'
    value = hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else ''
    if r.get('capture_sha256', value) != value:
        raise ValueError(f'Changed live snapshot in {folder}')
    return value


def pair(live, cold):
    sources = set()
    for r, folder in live:
        if 'cold' in r:
            raise ValueError('Cold run supplied as live')
        key = digest(r, folder)
        if key and 'adapter_error' not in r:
            sources.add(key)
    for r, folder in cold:
        if r['sha256'] != live[0][0]['sha256']:
            raise ValueError(f'Different cold PRG in {folder}')
        if 'adapter_error' in r or 'unavailable' in r:
            continue
        key = r.get('candidate_sha256')
        if key not in sources or not (r.get('cold_block') or r.get('cold_reload')):
            raise ValueError(f'Unpaired cold test in {folder}')
    lv, ls = summarize([explain(r, folder) for r, folder in live])
    cv, cs = summarize([assess(r) for r, _ in cold])
    if 'Mixed' in (lv, cv):
        status = 'Mixed'
    elif lv == cv == 'Strict pass':
        status = 'Passed'
    elif 'Harness error' in (lv, cv):
        status = 'Harness error'
    elif any(v in ('Activity lost', 'BASIC detected', 'Restore failed') for v in (lv, cv)):
        status = 'Runtime failure'
    elif lv == 'Restore blocked' or cv in ('Cold blocked', 'Restore blocked'):
        status = 'Blocked'
    else:
        status = 'Incomplete'
    group = category(lv, ls) if lv != 'Strict pass' else category(cv, cs)
    return dict(result=status, category=group, live=lv, live_reason=ls, cold=cv, cold_reason=cs)


def report(names, live, cold, dest, previous):
    prior = {}
    if previous:
        with previous.open(encoding='utf-8-sig') as f:
            prior = {r['sha256']: r['result'] for r in csv.DictReader(f)}
    rows, details = [], []
    for i, name in enumerate(names, 1):
        if not live.get(i) or not cold.get(i):
            raise ValueError(f'Missing result for {name}')
        sha = live[i][0][0]['sha256']
        row = dict(game=name, **pair(live[i], cold[i]), previous=prior[sha] if previous else '',
                   sha256=sha, attempts=len(live[i])+len(cold[i]))
        rows.append(row)
        for mode, attempts in [('Live', live[i]), ('Cold', cold[i])]:
            for r, folder in attempts:
                v, reason = explain(r, folder)
                times = {p: (r.get(p+'Samples') or [{}])[-1].get('seconds','')
                         for p in ('launch','resume','restore')}
                key = digest(r, folder) if mode == 'Live' else r.get('candidate_sha256','')
                details.append(dict(game=name, mode=mode, run=folder.parent.name, result=v,
                                    reason=reason, **times, irq_steps=r.get('irq_steps',''),
                                    snapshot_sha256=key, prg_sha256=sha))
    dest.mkdir(exist_ok=True, parents=True)
    for name, data in [('games', rows), ('attempts', details)]:
        with (dest/(name+'.csv')).open('w', encoding='utf-8-sig', newline='') as f:
            w = csv.DictWriter(f, fieldnames=data[0])
            w.writeheader()
            w.writerows(data)
    for key in ('result','live','cold','category'):
        print(key, Counter(r[key] for r in rows))
    render(dest, rows, details)

def render(dest, rows, details):
    esc = html.escape
    summary = Counter(r['result'] for r in rows)
    tags = ''.join(f'<option>{esc(v)}</option>' for v in sorted(summary))
    metrics = ''.join(f'<span><b>{n}</b> {esc(v)}</span>' for v, n in sorted(summary.items()))
    body = []
    for row in sorted(rows, key=lambda r: (r['result']=='Passed', r['result']!='Mixed', r['category'], r['game'])):
        game = row['game']
        attempts = []
        for t in details:
            if t['game'] != game:
                continue
            phases = ('launch','restore','resume') if t['mode']=='Cold' else ('resume','restore')
            windows = ' · '.join(f"{p} {t[p]}s" for p in phases if t[p]!='')
            attempts.append(f"<li><strong>{esc(t['run'])} · {esc(t['result'])}</strong> "
                            f"{esc(t['reason'])} <small>{windows}</small></li>")
        badge = 'ok' if row['result']=='Passed' else 'warn'
        body.append(f"""<article data-status="{esc(row['result'])}">
        <details><summary><strong>{esc(game)}</strong>
        <small>{esc(row['category'])} · {row['attempts']} attempts</small></summary>
        <p>0.9P.1 live · {esc(row['previous'] or 'unavailable')}</p>
        <ul>{''.join(attempts)}</ul></details>
        <b class="{badge}">{esc(row['result'])}</b>
        <div>{esc(row['live'])}<small>{esc(row['live_reason'])}</small></div>
        <div>{esc(row['cold'])}<small>{esc(row['cold_reason'])}</small></div></article>""")
    page = """<!doctype html><html lang=en><meta charset=utf-8>
    <meta name=viewport content="width=device-width,initial-scale=1">
    <title>Monkey Freeze · 0.9Q.1 pilot</title>
    <style>
    body{font:16px/1.45 system-ui;background:#101821;color:#ebf3fb;margin:4vw auto;width:93%;max-width:1360px}
    h1{letter-spacing:-1px;margin:4px 0}p{max-width:90ch;color:#bcc9db}
    span,input,select{display:inline-block;font:inherit;color:inherit;background:#223144;border:0;padding:9px 14px;border-radius:7px;margin:4px}
    article,header{display:grid;grid-template-columns:26% 13% 28% 1fr;gap:1%;padding:14px;border-bottom:1px solid #324153}
    header{background:#223144;margin-top:18px}summary{cursor:pointer}li{margin-bottom:10px}
    small{display:block;color:#bac8d8;margin-top:4px}.ok,a,h4{color:#63dcc4}.warn{color:#ffc777}
    [hidden]{display:none}@media(max-width:800px){article{display:block}header{display:none}article>*{margin-bottom:9px}}
    </style>""" + f"""
    <h4>MONKEY FREEZE &nbsp; / &nbsp; 0.9Q.1 &nbsp; / &nbsp; VICE</h4>
    <h1>{len(rows)} crunched PRGs · restore pilot</h1>{metrics}
    <p>Live tests save, resume, freeze again and reload. Cold tests start from that exact file,
    reload it at the first freeze, then freeze and resume again. Each successful pair covers five
    activity windows of at least 30 emulated PAL seconds. No raw fallback.</p>
    <p>Blocked means the app refused a step. Mixed means different outcomes across attempts.
    Expand a game for timings and retries. Emulator startup errors are reported separately.
    A pass can occur in a demo. Sound, controls and physical hardware are untested.</p>
    <input id=q placeholder="Find game or reason" aria-label="Search">
    <select id=s aria-label="Result"><option value="">All outcomes</option>{tags}</select>
    <output id=n></output> &nbsp; <a href="games.csv">Games CSV</a> · <a href="attempts.csv">Attempts CSV</a>
    <header><strong>Game / history</strong><strong>Overall</strong><strong>Live restore</strong><strong>Cold start + reload</strong></header>
    {''.join(body)}""" + """
    <script>
    const search=document.querySelector('#q'), filter=document.querySelector('#s');
    function update(){
      let count=0;
      for(const a of document.querySelectorAll('article')){
        a.hidden=!!((filter.value && filter.value!==a.dataset.status) ||
          !a.textContent.toLowerCase().includes(search.value.toLowerCase().trim()));
        if(!a.hidden) count++;
      }
      document.querySelector('#n').textContent=count+' shown';
    }
    search.oninput=filter.onchange=update;update();
    </script></html>"""
    (dest/'index.html').write_text(page, encoding='utf8')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--live', type=Path, nargs='+', required=True)
    parser.add_argument('--cold', type=Path, nargs='+')
    parser.add_argument('--stage', type=Path)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--previous', type=Path)
    args = parser.parse_args()
    names = Path(__file__).with_name('freeze_pilot.txt').read_text(encoding='utf8').splitlines()
    live = collect(args.live, names)
    if args.stage:
        stage(live, args.stage)
    if args.output:
        if not args.cold:
            parser.error('Reporting requires --cold results')
        report(names, live, collect(args.cold, names), args.output, args.previous)


if __name__ == '__main__':
    main()
