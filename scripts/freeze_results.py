"""Aggregate VICE pilot runs. First folder supplies baseline tests, remaining folders are follow-ups."""
import argparse
import base64
import csv
import html
import json
from collections import Counter, defaultdict
from pathlib import Path

PHASES = ['launch', 'resume', 'restore']


def strict_assess(r):
    """An approved plan alone is insufficient. Require release and both timed observations."""
    if 'activity_failure' in r:
        reason = r['activity_failure']
        if 'CPU JAM' in reason:
            pc = next((line[3:7] for line in r.get('failure_history','').splitlines()
                       if line.startswith('.C:') and ' JAM ' in line), None)
            if pc:
                reason += f' · PC ${pc.upper()}'
        return 'Activity lost', reason
    if 'adapter_error' in r:
        return 'Harness error', r['adapter_error']
    for phase in PHASES:
        frames = [r[phase+str(i)] for i in range(3) if phase+str(i) in r]
        if (any(s.get('basic') for s in frames) or r.get(phase+'End',{}).get('basic')
                or len(frames)==3 and all(0xe5cd <= int(s['pc'],16) <= 0xe5d4
                                          and s['irq']=='ff48' for s in frames)):
            return 'BASIC detected','BASIC prompt or KERNAL input loop during '+phase
    # The local VICE bridge holds the next HTTP request while advancing
    # the emulator through a timed observation. This is a transport timeout.
    if r.get('failure') == 'Error: "timeout: global"':
        return 'Harness error', 'Pilot transport timed out during ' + r['phase']
    if r.get('cold_block'):
        return 'Cold blocked', r['cold_block']
    if r.get('unavailable'):
        return 'Not run', r['unavailable']
    application = r.get('application','')
    evidence = r.get('trace','')
    if 'No monitor IRQ evidence' in evidence:
        return 'Missing evidence', 'Two IRQ fetches and the interrupt settings could not be sampled at both pauses.'
    if application.startswith('Application check blocked'):
        reason = application.partition(' · ')[2].split('. Try Game')[0]
        if 'Expected raster IRQ' in reason:
            evidence = r.get('resumeEvidence' if 'Current freeze' in reason else 'launchEvidence')
            if evidence:
                vic, (cia1,cia2) = evidence[3]&15, evidence[4]
                reason = (f'Unsupported interrupt masks · VIC ${vic:02X}, CIA1 ${cia1:02X}, CIA2 ${cia2:02X}. '
                          + ('Raster IRQ disabled.' if not vic&1 else 'No matching interrupt profile.'))
        if 'Timer B phase or latch' in reason:
            reason += ' VICE sampling cannot confirm the Timer B write history.'
        return 'Restore blocked', reason
    if not r.get('application_restore') or r.get('phase')!='complete':
        return 'Restore failed', r.get('failure','No checked application restore')
    if ('Strict application restore' not in evidence or not application.startswith('Application check passed')
            or 'Application restore PC=' not in evidence or 'Restored PC=' in evidence):
        return 'Missing evidence', 'Checked application path unverified'
    if 'cold_reload' in r and 'Refrozen after reload PC=' not in evidence:
        return 'Missing evidence', 'Second freeze after cold reload unverified'
    for phase in (PHASES if 'cold' in r else ('resume','restore')):
        samples = r.get(phase+'Samples',[])
        if not samples or samples[-1]['seconds'] < max(30,r['seconds']):
            return 'Incomplete', 'Short activity window during '+phase
        if any(s.get('IRQ') is not True or s.get('NMI') is False for s in samples):
            return 'Activity lost', 'Interrupt fetch missing during '+phase
        if r[phase+'End'].get('basic'):
            return 'BASIC detected', 'BASIC prompt at end of '+phase
    verdict,reason = activity(r)
    if verdict=='Smoke pass':
        if 'cold_reload' in r:
            return 'Strict pass','Cold boot, original slot reload, second freeze and resume passed.'
        return 'Strict pass','Checked load and both activity windows completed.'
    return verdict,reason


def assess(r):
    return strict_assess(r) if r.get('strict') else activity(r)


def activity(r):
    if 'activity_failure' in r:
        return 'Review', r['activity_failure']
    if 'adapter_error' in r:
        return 'Harness error', r['adapter_error']
    if r['phase'] != 'complete':
        if any('JMP $E117' in r.get(p+'Code', '') for p in PHASES):
            return 'Freeze failed', 'Cartridge stack guard at $E117. Pre-interrupt SP must be at least $15.'
        return 'Transfer failed', r.get('failure',r['phase'])
    for phase in PHASES:
        frames = [r[phase+str(i)] for i in range(3)]
        if any(s.get('basic') for s in frames) or all(
                0xe5cd <= int(s['pc'],16) <= 0xe5d4 and s['irq']=='ff48' for s in frames):
            return 'BASIC detected', 'BASIC prompt or KERNAL input loop during '+phase
        if any(b['cycles']<=a['cycles'] for a,b in zip(frames,frames[1:])):
            return 'Review', 'CPU clock stopped during '+phase
        if 'load fffe' not in r[phase+'IRQ']:
            return 'Review', 'No IRQ vector fetch sampled during '+phase
        if phase != 'launch' and 'load fffa' in r.get('launchNMI','') and 'load fffa' not in r.get(phase+'NMI',''):
            return 'Review', 'NMI activity disappeared during '+phase
        if len({(s['screen'],s['ram']) for s in frames})==1:
            return 'Review', 'Static screen and zero page during '+phase
    return 'Smoke pass', 'CPU, IRQ and sampled memory or display active across all three stages.'


def category(result, reason):
    if result not in ('Restore blocked', 'Cold blocked'):
        return result
    for token, label in [('Raster IRQ check failed','Interrupt masks'), ('Unsupported interrupt masks','Interrupt masks'),('PC is in','CPU execution address'),
                         ('live timer latch','NMI timer latch'), ('Timer B phase','Timer B evidence'), ('KERNAL','KERNAL IRQ'),
                         ('indirect','Indirect IRQ'), ('raster','Raster IRQ'), ('IRQ sequence','Raster IRQ'),
                         ('CPU mapping','CPU mapping'), ('CIA','CIA controls'), ('bank','VIC bank'),
                         ('behind I/O','RAM under I/O'), ('hardware difference','Readback mismatch')]:
        if token.lower() in reason.lower():
            return label
    return 'Other checks'


def strict_report(runs, dest, prior):
    rows, cards, raw = [], [], []
    for key, tests in runs.items():
        if not all(r.get('strict') for r,_ in tests):
            raise ValueError('Use separate folders for strict and legacy pilots')
        base = tests[0][0]
        attempts = [assess(r) for r,_ in tests]
        # Replace only a technical startup failure with the first usable run.
        i = next((i for i,(v,_) in enumerate(attempts) if v!='Harness error'),0)
        r, folder = tests[i]
        verdict, reason = attempts[i]
        outcomes = [v for v,_ in attempts if v!='Harness error']
        if 'Strict pass' in outcomes and any(v!='Strict pass' for v in outcomes):
            verdict = 'Mixed'
            reason = ' / '.join(dict.fromkeys(s for v,s in attempts if v not in ('Strict pass','Harness error')))
        if verdict!='Mixed':
            for priority in ('Activity lost','BASIC detected','Restore failed'):
                found = next((j for j,(v,_) in enumerate(attempts) if v==priority),None)
                if found is not None:
                    i = found
                    verdict,reason = attempts[i]
                    r,folder = tests[i]
                    break
        group = category(attempts[i][0],attempts[i][1])
        row = dict(game=r['name'],result=verdict,category=group,reason=reason,
                   previous=prior.get(key,''),baseline=attempts[0][0],attempts=len(tests),
                   checked_restore=bool(r.get('application_restore')),phase=r['phase'],sha256=key)
        for phase in ('launch','resume'):
            data = r.get(phase+'Evidence')
            row[phase+'_irq'] = f'${data[0]:04X}' if data else ''
            row[phase+'_raster'] = data[1] if data else ''
            row[phase+'_masks'] = ' / '.join(f'${v:02X}' for v in [data[3]&15,*data[4]]) if data else ''
        for p in ('resume','restore'):
            row[p+'_seconds'] = r.get(p+'Samples',[{}])[-1].get('seconds','')
        row['all_results']=' | '.join(v+' · '+s for v,s in attempts)
        rows.append(row)
        raw.extend(t for t,_ in tests)
        details=[]
        for (t,_),(v,s) in zip(tests,attempts):
            times=' · '.join(f"{p} {t[p+'Samples'][-1]['seconds']:.2f}s"
                             for p in ('resume','restore') if t.get(p+'Samples'))
            details.append(f"{v} · {s}\n{times}\n"+t.get('trace','')+t.get('adapter_error',''))
        pics=''
        for p,label in [('launch2','Launch'),('resumeEnd','Resume'),('restoreEnd','Restore')]:
            img=folder/(p+'.png')
            if img.exists():
                src=base64.b64encode(img.read_bytes()).decode()
                pics+=f'<figure><img src="data:image/png;base64,{src}" alt="{label}"><figcaption>{label}</figcaption></figure>'
        timing=' · '.join(f"{p.title()} {row[p+'_seconds']}s" for p in ('resume','restore') if row[p+'_seconds'])
        if row['launch_irq'] and row['resume_irq']:
            timing+=f" · IRQ {row['launch_irq']} → {row['resume_irq']} · Raster {row['launch_raster']} → {row['resume_raster']}"
        if row['previous']:
            timing+=' · Previous pilot '+row['previous']
        logs=html.escape('\n\n'.join(details))
        card=f"""<article><section><small>{html.escape(group)}</small>
        <h3>{html.escape(r['name'])}</h3><strong>{verdict}</strong> {html.escape(reason)}
        <p>{html.escape(timing)}</p><details><summary>All attempts ({len(tests)})</summary><pre>{logs}</pre></details>
        </section><aside>{pics}</aside></article>"""
        cards.append((verdict=='Strict pass',group,r['name'],card))
    dest.mkdir(exist_ok=True,parents=True)
    with (dest/'monkey-freeze-level2.csv').open('w',encoding='utf-8-sig',newline='') as f:
        w=csv.DictWriter(f,fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    (dest/'monkey-freeze-traces.json').write_text(json.dumps(raw,indent=2),encoding='utf8')
    counts=Counter(row['result'] for row in rows)
    print(counts)
    summary=' · '.join(f'{n} {v.lower()}' for v,n in counts.most_common())
    groups=Counter(row['category'] for row in rows if row['result']=='Restore blocked')
    breakdown='<p>Blocked loads by reason<br>'+' · '.join(f'{v} ({n})' for v,n in groups.most_common())+'</p>'
    page="""<!doctype html><html lang=en><meta charset=utf-8><title>Monkey Freeze 0.9P.1 | Strict VICE pilot</title>
    <meta name=viewport content="width=device-width,initial-scale=1">
    <style>body{max-width:1200px;margin:4% auto;background:#10171a;color:#ddeded;font:16px/1.5 system-ui;padding:0 3%}
    a,small{color:#79e8cc}strong,h2{color:#ffc277}article{padding:18px 0;border-top:1px solid #34454a;display:flex;gap:16px;flex-wrap:wrap}
    section{flex:1;min-width:270px}aside{width:min(100%,600px);display:flex}figure{width:32%;margin:0 .5%}img{width:100%;image-rendering:pixelated}
    figcaption,summary,section p{color:#9eb5bd;font-size:14px}summary{cursor:pointer}h3{margin:4px 0}
    pre{white-space:pre-wrap;overflow-wrap:anywhere}p{max-width:90ch}
    input{background:#223236;color:white;font:inherit;padding:9px;border:1px solid #66858b;border-radius:6px;margin-bottom:20px}</style>
    <h1>Monkey Freeze 0.9P.1 · Strict VICE pilot</h1><h2>"""+summary+"</h2>"+breakdown+"""
    <p>Each pass requires the application restore plan, recovery verification and at least 30 PAL seconds of activity after both resume and load. A blocked check stops before restoring. Mixed means a repeat passed and another attempt did not. Timings and pictures show the first usable attempt, prioritising a runtime failure for games that never passed.</p>
    <p>VICE samples interrupt vectors and settings. It lacks the full Ultimate write history. Tests cover launch and attract screens, without audio or interactive gameplay verification.</p>
    <p><a href="monkey-freeze-level2.csv">Results CSV</a> · <a href="monkey-freeze-traces.json">All monitor traces</a></p>
    <input type=search placeholder="Find a game or reason" aria-label="Search">
    """+''.join(c[-1] for c in sorted(cards))+"""
    <script>document.querySelector('input').oninput=e=>{for(const a of document.querySelectorAll('article'))
    a.style.display=a.textContent.toLowerCase().includes(e.target.value.toLowerCase())?'':'none'}</script></html>"""
    (dest/'monkey-freeze-level2.html').write_text(page,encoding='utf8')


def report(roots, dest, previous=None):
    prior = {}
    if previous:
        with previous.open(encoding='utf-8-sig') as f:
            prior = {row['sha256']:row['result'] for row in csv.DictReader(f)}
    runs = defaultdict(list)
    for root in roots:
        for path in sorted(root.glob('*/result.json')):
            r = json.loads(path.read_text(encoding='utf8'))
            if root!=roots[0] and r['sha256'] not in runs:
                continue
            runs[r['sha256']].append((r,path.parent))
    if not runs:
        raise ValueError('No results')
    if any(r.get('strict') for tests in runs.values() for r,_ in tests):
        return strict_report(runs,dest,prior)
    rows, cards, raw = [], [], []
    for key,tests in runs.items():
        base,folder = tests[0]
        verdict,reason = assess(base)
        extra = [r for r,_ in tests[1:]]
        if any(assess(r)[0]=='Freeze failed' for r in extra) and 'Missing freeze record' in reason:
            verdict, reason = next(assess(r) for r in extra if assess(r)[0]=='Freeze failed')
        if any('JMP $FCE2' in r.get('resumeHistory','') for r in extra):
            reason += '. Follow-up caught a jump to KERNAL reset at $FCE2.'
            if any('LDX $DC06' in r.get('resumeHistory','') and
                   'LDY $DC07' in r['resumeHistory'] and 'exec 0513' in r.get('resumeBreakpoint','')
                   for r in extra):
                reason += ' CIA1 Timer B check entered the reset path at $0513.'
        if any('load fffa' in r.get('launchNMI','') and 'load fffa' not in r.get('resumeNMI','') for r in extra):
            reason += '. NMI activity lost on generic resume.'
        if any('profile' in r and assess(r)[0]=='Smoke pass' for r in extra):
            if verdict=='Review':
                verdict = 'Profile needed'
            reason += ' Matched release profile passed.'
        response = next((d for r,d in tests if r['phase']=='complete' and 'input' in r
                         and r['input']['screen'] != r['restore2']['screen']
                         and len({r['restore'+str(i)]['screen'] for i in range(3)})==1),None)
        if response and verdict=='Review':
            verdict = 'Input response'
            reason += '. Static display changed after simulated joystick input. See the fourth image.'
        failures = [r['activity_failure'] for r,_ in tests if 'activity_failure' in r]
        if verdict=='Smoke pass' and 'application' in base and not base.get('application_restore'):
            verdict='Transfer only'
        if failures:
            verdict, reason = 'Review', failures[0]
        cold = [assess(r)[0] for r in extra if 'cold' in r and 'adapter_error' not in r]
        earlier = prior.get(key,'')
        if earlier:
            reason += ' Previous result · '+earlier+'.'
        row = dict(game=base['name'],result=verdict,previous=earlier,baseline=assess(base)[0],reason=reason,cold=cold[-1] if cold else '',
                   transfer=base['phase'],sha256=key)
        row['application'] = base.get('application','Not tested')
        row['checked_restore'] = base.get('application_restore',False)
        pictures = ''
        for phase in PHASES:
            samples = [base[phase+str(i)] for i in range(3) if phase+str(i) in base]
            row[phase+'_irq'] = samples[-1]['irq'] if samples else ''
            for field in ('screen','ram'):
                row[phase+'_'+field+'_variants'] = len({s[field] for s in samples})
            end = base.get(phase+'Samples')
            row[phase+'_seconds'] = end[-1]['seconds'] if end else ''
            image = folder/(phase+('End.png' if end else '2.png'))
            if image.exists():
                uri = base64.b64encode(image.read_bytes()).decode()
                pictures += f'<img alt="{phase}" title="{phase}" src="data:image/png;base64,{uri}">'
        if (folder/'restoredEarly.png').exists():
            uri = base64.b64encode((folder/'restoredEarly.png').read_bytes()).decode()
            pictures += f'<img alt="First restored frame" title="Early frame after slot load" src="data:image/png;base64,{uri}">'
        if response:
            uri = base64.b64encode((response/'input.png').read_bytes()).decode()
            pictures += f'<img alt="After input" title="After input" src="data:image/png;base64,{uri}">'
        rows.append(row)
        raw.extend([r for r,_ in tests])
        detail = '\n\n'.join(('Cold start' if 'cold' in r else 'Live slot' if 'live_reference' in r else 'Profile' if 'profile' in r else 'PRG')
                            +' · '+assess(r)[0]+''.join(f" · {p} {r[p+'Samples'][-1]['seconds']:.1f}s"
                            for p in PHASES if r.get(p+'Samples'))+'\n'+r.get('trace',r.get('adapter_error','')) for r,_ in tests)
        app = html.escape(row['application'])
        if row['checked_restore']:
            app += ' · Checked restore completed'
        elif base['phase']=='complete':
            app += ' · Transfer test only'
        text = (f'<article><section><b>{html.escape(base["name"])}</b><br>'
                f'<strong>{verdict}</strong> {html.escape(reason)}'
                + f'<br>{app}'
                + ('<br>Cold run · '+cold[-1] if cold else '')
                + '<details><summary>Transfer logs</summary><pre>'+html.escape(detail)+'</pre></details></section>'
                + '<aside>'+pictures+'</aside></article>')
        cards.append((verdict=='Smoke pass',base['name'],text))
    dest.mkdir(exist_ok=True,parents=True)
    with (dest/'monkey-freeze-level2.csv').open('w',encoding='utf-8-sig',newline='') as f:
        writer = csv.DictWriter(f,fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    (dest/'monkey-freeze-traces.json').write_text(json.dumps(raw,indent=2),encoding='utf8')
    counts = Counter(row['result'] for row in rows)
    print(counts)
    heading = ' · '.join(f'{n} {k.lower()}' for k,n in counts.items())
    page = """<!doctype html><html lang=en><meta charset=utf-8><title>Monkey Freeze | VICE pilot</title>
    <meta name=viewport content="width=device-width,initial-scale=1">
    <style>body{max-width:1200px;margin:4% auto;background:#10171a;color:#ddeded;font:16px/1.5 system-ui;padding:0 3%}
    a,b{color:#79e8cc}strong,h2{color:#ffc277}article{padding:16px 0;border-top:1px solid #34454a;display:flex;gap:16px;flex-wrap:wrap}
    section{flex:1;min-width:270px}aside{width:min(100%,600px)}img{width:32%;margin:0 .5%;image-rendering:pixelated}
    summary{cursor:pointer;color:#9eb5bd}pre{white-space:pre-wrap;overflow-wrap:anywhere}p{max-width:90ch}
    input{background:#223236;color:white;font:inherit;padding:9px;border:1px solid #66858b;border-radius:6px;margin-bottom:20px}</style>
    <h1>Monkey Freeze · VICE pilot</h1><h2>""" + heading + """</h2>
    <p>Tests start from a crunched PRG or a matched cold save, capture a pause, resume, freeze again and restore. Live reference runs load the selected game slot at the second pause.
    Screens show launch, resume and restore from left to right. For live slot loads the fourth image shows gameplay immediately after loading. Follow-up tests are separate.
    Monitor evidence covers IRQ fetches, raster target and interrupt masks. Transfer-only runs did not complete a checked application restore. A smoke pass measures short-term activity. It cannot verify controls, sound, prolonged play or hardware restore eligibility.</p>
    <p><a href="monkey-freeze-level2.csv">Results CSV</a> · <a href="monkey-freeze-traces.json">All monitor traces</a></p>
    <input type=search placeholder="Find a game or result" aria-label="Search">
    """ + ''.join(card for _,_,card in sorted(cards)) + """
    <script>document.querySelector('input').oninput=e=>{for(const a of document.querySelectorAll('article'))
    a.style.display=a.textContent.toLowerCase().includes(e.target.value.toLowerCase())?'':'none'}</script></html>"""
    (dest/'monkey-freeze-level2.html').write_text(page,encoding='utf8')


if __name__=='__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('runs',type=Path,nargs='+')
    parser.add_argument('--output',type=Path,default=Path('reports'))
    parser.add_argument('--previous',type=Path,help='Prior pilot CSV to compare by exact PRG fingerprint')
    args = parser.parse_args()
    report(args.runs,args.output,args.previous)
