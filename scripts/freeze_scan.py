"""After cargo build -p monkey-commander-infra --example freeze_scan, run
python scripts/freeze_scan.py COLLECTION SAVE_ROOT [SAVE_ROOT ...] [--notes notes.json]
Notes map exact PRG SHA-256 to [hardware verdict, observation].
"""
import argparse
import csv
import hashlib
import json
import os
import subprocess
from collections import Counter, defaultdict
from pathlib import Path

PREFIX = bytes.fromhex(
    'ce19d04e11d0a9008d20d08d21d0aa9d00d89d00d99d00da9de8dae8d0f1a2fb'
    '9a86cca013b930fd9914038810f7a2192c11d010fb2c11d030fbcad0f320a3fd2e11d0'
)


def layout(b):
    base = int.from_bytes(b[:2], 'little')
    irq = {0x314: 0x33c, 0x2a7: 0x2a7}.get(base)
    if not irq or base + len(b) - 2 != 65536:
        return ''
    offset = 2 + 0x314 - base
    if b[offset:offset+2] != irq.to_bytes(2, 'little') or not b.startswith(PREFIX, 2+irq-base):
        return ''
    return 'OneLoad64 $%04X–$FFFF, IRQ $%04X. Overlaps $CFF0.' % (base, irq)


def inspect(paths):
    exe = Path('target/debug/examples/freeze_scan' + ('.exe' if os.name == 'nt' else ''))
    result = subprocess.run([exe], input=''.join(f'{p}\n' for p in paths),
                            encoding='utf8', stdout=subprocess.PIPE, check=True)
    return dict(zip(paths, map(json.loads, result.stdout.splitlines()), strict=True))


def export(path, records, fields):
    with path.open('w', encoding='utf-8-sig', newline='') as f:
        writer = csv.writer(f)
        writer.writerow(fields)
        for row in records:
            writer.writerow(["'"+s if s.lstrip().startswith(('=', '-', '+', '@')) else s
                             for s in (str(row[key]) for key in fields)])


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('collection', type=Path)
    ap.add_argument('roots', nargs='+', type=Path)
    ap.add_argument('--notes', type=Path)
    ap.add_argument('--output', type=Path, default=Path('reports'))
    args = ap.parse_args()
    notes = json.loads(args.notes.read_text(encoding='utf-8-sig')) if args.notes else {}
    for root in [args.collection, *args.roots]:
        if not root.is_dir():
            ap.error(f'Missing directory {root}')
    files = sorted(p for p in args.collection.rglob('*')
                   if p.suffix.lower() == '.prg' and p.parent.name.lower() in ('crunched', 'uncrunched'))
    if not files:
        ap.error('No Crunched or Uncrunched PRGs found')
    saves = sorted({p for root in args.roots for p in (root/'Games').rglob('*.mfreeze')})
    results = inspect(files + saves)
    matches = defaultdict(list)
    games = []
    for p in files:
        result = results[p]
        if 'error' in result:
            raise OSError(f"{p}: {result['error']}")
        b = p.read_bytes()
        digest = hashlib.sha256(b).hexdigest()
        if result.get('hash', digest) != digest:
            raise ValueError(f'File changed during scan: {p}')
        alt = layout(b)
        launch = 'Launch compatible' if result['accepted'] else (
            'Alternative loader required' if alt else 'Launch check failed')
        release = next((part.split('Collection-')[-1] for part in p.parts
                        if 'OneLoad64-Games-Collection-' in part), args.collection.name)
        kind = p.parent.name.title()
        verdict, note = notes.get(digest, ('Untested', ''))
        games.append(dict(file=p.name, release=release, format=kind, launch=launch,
                          hardware=verdict, observation=note, detail=alt or result['detail'],
                          sha256=digest, path=str(p)))
        matches[digest].append(f'{release} {kind} {p.name}')

    snapshots = []
    by_hash = defaultdict(list)
    for p in saves:
        s = results[p]
        key = s.get('hash', '')
        row = dict(file=p.name, game=s.get('name',''), sha256=key,
                   matches=' | '.join(matches.get(key, [])), path=str(p),
                   preflight=('Unreadable' if 'error' in s else
                              'Eligible' if s['eligible'] else 'Capture only'),
                   profile=s.get('profile', s.get('error')))
        snapshots.append(row)
        if key:
            by_hash[key].append(row)
    for game in games:
        items = by_hash[game['sha256']]
        game['recovery'] = sum(s['file'].startswith('Recovery') for s in items)
        game['saves'] = len(items) - game['recovery']
        game['eligible'] = sum(s['preflight']=='Eligible' for s in items)
        if items and game['hardware']=='Untested':
            game['hardware'] = 'Captured only'

    dest = args.output
    dest.mkdir(exist_ok=True, parents=True)
    export(dest/'monkey-freeze-level1.csv', games, list(games[0]))
    export(dest/'monkey-freeze-snapshots.csv', snapshots,
           ['game','file','preflight','profile','matches','sha256','path'])
    print(Counter((g['release'], g['format'], g['launch']) for g in games))
    print(Counter(g['detail'] for g in games if g['launch']=='Launch check failed').most_common(6))
    print(Counter((s['game'], s['preflight'], s['matches']) for s in snapshots))
    template = Path(__file__).with_suffix('.html').read_text(encoding='utf8')
    payload = json.dumps(games, ensure_ascii=True).replace('<', r'\u003c')
    (dest/'monkey-freeze-level1.html').write_text(template.replace('/*DATA*/',payload), encoding='utf8')


if __name__ == '__main__':
    main()
