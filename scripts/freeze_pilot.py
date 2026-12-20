"""VICE 3.9 smoke test. Build the freeze_pilot example and run from the repo root.
python scripts/freeze_pilot.py PATH_TO_X64SC CRUNCHED_DIRECTORY
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import hashlib
import http.server
import json
import re
import os
import socket
import sys
import subprocess
import tempfile
import time
import urllib.parse
from pathlib import Path

HOST = '127.0.0.1'
TOKEN = b'LINKTEST'


class Vice:
    def __init__(self, sock, folder, result):
        self.sock = sock
        self.folder = folder
        self.result = result
        self.stage = 0
        self.error = None

    def prompt(self):
        data = bytearray()
        while not re.search(rb'\(C:\$....\) $', data[-16:]):
            block = self.sock.recv(65536)
            if not block or len(data) > 2_000_000:
                raise RuntimeError('Monitor connection lost or excess output')
            data.extend(block)
        return data.decode(errors='replace')

    def cmd(self, text):
        self.sock.sendall((text+'\n').encode())
        return self.prompt()

    def run(self, interval):
        self.sock.sendall(b'x\n')
        time.sleep(interval)
        r = self.cmd('r')
        if '.;' not in r:
            r += self.prompt()
        return r

    def read(self, addr, n):
        text = self.cmd('m %04x %04x' % (addr, addr+n-1))
        data = bytes.fromhex(''.join(line[9:60] for line in text.splitlines() if line.startswith('>C:')))
        if len(data) != n:
            raise RuntimeError(f'Invalid monitor read {addr:x} {len(data)}/{n}: {text[:100]}')
        return data

    def write(self, addr, data):
        if len(data) <= 16:
            self.cmd('> %04x ' % addr + data.hex(' '))
        else:
            window = self.folder/'window.bin'
            window.write_bytes(data)
            self.cmd('bank ram')
            self.cmd('bload "%s" 0 %04x' % (window.as_posix(), addr))
            self.cmd('bank cpu')
        if addr == 0x3e8 or (0x100 <= addr < 0x200 and len(data)==1 and data[0]):
            if data not in (b'Z', b'[', b'\\'):
                self.run(.014)
                return False
            # Sample before RTI. Games can change the timer periods again
            # immediately after release, so later samples are not equivalent.
            if self.result.get('cold') or self.stage:
                timers = self.cia1_latches(self.cmd('io dc00'))
                if timers:
                    self.result.setdefault('releaseCIA1', {})[str(self.stage)] = timers
            if self.stage != 1 or 'fixture' not in self.result:
                return True
            # The raw pause lacks the write-only raster comparator.
            _, line, mode, *_ = self.result['fixtureEvidence']
            if not 0 <= line <= 311:
                raise ValueError('Invalid PAL raster target')
            self.cmd('bank io')
            self.cmd('> d011 %02x %02x' % ((mode & 127) | ((line >> 1) & 128), line & 255))
            self.cmd('bank cpu')
            return True
        return addr == 198

    def sample(self, label):
        regs = self.cmd('r')
        pc = re.search(r'\.;([0-9a-fA-F]{4}) .*?(\d+)\s*\n', regs)
        if not pc:
            raise RuntimeError('Missing registers: '+regs[:200])
        image = self.folder/(label+'.png')
        self.cmd('screenshot "' + image.as_posix() + '" 2')
        screen = self.cmd('screen').lower()
        self.result[label] = dict(pc=pc[1], cycles=int(pc[2]), sp=pc[0].split()[4],
                                  basic='ready.' in screen and 'commodore 64 basic' in screen,
                                  irq=self.read(0xfffe,2)[::-1].hex(),
                                  screen=hashlib.sha256(image.read_bytes()).hexdigest()[:16],
                                  ram=hashlib.sha256(self.read(2,254)).hexdigest()[:16])

    def observe(self, command):
        watch = self.cmd(command)
        if 'WATCH' not in watch.upper() and 'BREAK' not in watch.upper():
            raise RuntimeError('Watchpoint unavailable: '+watch)
        self.sock.sendall(b'x\n')
        self.sock.settimeout(.12)
        try:
            hit = self.prompt()
        except TimeoutError:
            hit = self.cmd('r')
            if '.;' not in hit:
                hit += self.prompt()
        finally:
            self.sock.settimeout(3)
        self.cmd('delete')
        return hit[:240]

    def soak(self, phase):
        # Warp speed depends on the host. Measure PAL time on the emulated CPU.
        start = self.result[phase+'0']['cycles']
        samples = self.result[phase+'Samples'] = []
        while True:
            self.run(.12)
            regs = self.cmd('r')
            fields = next(line.split() for line in regs.splitlines() if line.startswith('.;'))
            elapsed = (int(fields[-1]) - start) / 985248
            sample = dict(seconds=round(elapsed, 3), pc=fields[0][2:], sp=fields[4])
            samples.append(sample)
            history = self.cmd('chis 12')
            issue = None
            if re.search(r'\bJAM\b', history, re.I):
                issue = 'CPU JAM'
            elif len(samples)>1 and sample['seconds'] <= samples[-2]['seconds']:
                issue = 'CPU clock stopped'
            else:
                for vector, name in [('fffe','IRQ'), ('fffa','NMI')]:
                    if 'load '+vector in self.result.get('launch'+name,''):
                        hit = self.observe('watch load $'+vector)
                        sample[name] = 'load '+vector in hit
                        if not sample[name]:
                            issue = name+' fetch missing'
                            break
            if issue:
                self.result.setdefault('activity_failure', f'{issue} during {phase} at {elapsed:.2f}s')
                self.result['failure_history'] = history
                break
            if elapsed >= self.seconds:
                break
        self.sample(phase+'End')

    def monitor_irq(self):
        # Observe two real vector fetches, then let the dispatcher install
        # the next handler. The application checks vector and line together.
        hits = [self.observe('watch load $fffe') for _ in range(2)]
        if not all('load fffe' in hit for hit in hits):
            return
        irq = int(re.findall(r'\(C:\$([0-9a-fA-F]+)\)',hits[-1])[-1],16)
        self.cmd(f'step {self.irq_steps}')
        return irq

    def freeze(self, phase):
        irq = self.monitor_irq()
        # The emulator may deliver a pending raster interrupt between
        # cartfreeze and the cartridge NMI. Track vector fetches until NMI.
        self.cmd('watch load $fffe')
        self.cmd('watch load $fffa')
        self.cmd('cartfreeze')
        self.sock.settimeout(.25)
        try:
            for _ in range(64):
                self.sock.sendall(b'x\n')
                try:
                    hit = self.prompt()
                except TimeoutError:
                    self.cmd('r')
                    irq = None
                    break
                if 'load fffa' in hit:
                    break
                if 'load fffe' not in hit:
                    raise RuntimeError('Unexpected stop during freeze: '+hit[:120])
                if irq is not None:
                    irq = int(re.findall(r'\(C:\$([0-9a-fA-F]+)\)',hit)[-1],16)
            else:
                raise RuntimeError('No cartridge NMI after 64 IRQs')
        finally:
            self.sock.settimeout(3)
            self.cmd('delete')
        self.result[phase+'Freeze'] = self.run(.065)
        if irq is not None:
            self.frozen_settings(phase, irq)

    @staticmethod
    def cia1_latches(text):
        values = re.findall(r'Timer [AB]: [0-9a-fA-F]+ \(latched ([0-9a-fA-F]+)\)', text)
        return [int(v, 16) for v in values] if len(values) == 2 else None

    def frozen_settings(self, phase, irq):
        # cartfreeze may be delivered after another VIC update. Read the
        # comparator once the cartridge has actually stopped the program.
        vic = self.cmd('io d000')
        match = re.search(r'Raster cycle/line:.*?IRQ: *(\d+)',vic)
        cia = [self.cmd('io '+addr) for addr in ('dc00','dd00')]
        masks = [re.search(r'mask: ([0-9a-fA-F]+)', text) for text in cia]
        values = self.cia1_latches(cia[0])
        if values:
            self.result[phase+'CIA1'] = values
            (self.folder/(phase+'.cia1')).write_text(json.dumps(values),encoding='ascii')
        if not match or not all(masks):
            return
        self.cmd('bank io')
        mode = self.read(0xd011,1)[0]
        mask = self.read(0xd01a,1)[0]
        self.cmd('bank cpu')
        data = [irq,int(match[1]),mode,mask,[int(m[1],16) for m in masks]]
        nmi = self.result.get(phase+'NMI','')
        if 'load fffa' in nmi:
            targets = re.findall(r'\(C:\$([0-9a-fA-F]+)\)',nmi)
            if targets:
                (self.folder/(phase+'.nmi')).write_text(str(int(targets[-1],16)),encoding='ascii')
        self.result[phase+'Evidence'] = data
        (self.folder/(phase+'.json')).write_text(json.dumps(data),encoding='ascii')

    def advance(self):
        phases = ['launch','restore','resume'] if 'cold_reload' in self.result else ['launch','resume','restore']
        phase = phases[self.stage]
        self.result['phase'] = phase
        if phase == 'restore' and ('live_reference' in self.result or 'cold_reload' in self.result):
            self.run(.008)
            self.sample('restoredEarly')
        if self.stage and self.probe:
            self.result[phase+'Breakpoint'] = self.observe('break exec $%04x' % self.breakpoint)
            self.result[phase+'History'] = self.cmd('cpuhistory 24')
        self.run(self.startup if self.stage==0 else .23)
        for n in range(3):
            self.run(.065)
            self.sample(phase+str(n))
        # Observe a vector fetch rather than just polling the vector value.
        self.result[phase+'IRQ'] = self.observe('watch load $fffe')
        if self.probe:
            self.result[phase+'NMI'] = self.observe('watch load $fffa')
        self.run(.025)
        if self.seconds and (self.stage or 'cold' in self.result):
            self.soak(phase)
        if phase == 'restore' and self.input_mask:
            # VICE-only active-low input simulation via CIA1 port A.
            self.cmd('bank io')
            latch = self.read(0xdc00,1)[0]
            direction = self.read(0xdc02,1)[0]
            self.cmd('> dc00 %02x' % (latch & ~self.input_mask))
            self.cmd('> dc02 %02x' % (direction | self.input_mask))
            self.cmd('bank cpu')
            self.run(.015)
            self.cmd('bank io')
            self.cmd('> dc02 %02x' % direction)
            self.cmd('> dc00 %02x' % latch)
            self.cmd('bank cpu')
            self.run(.18)
            self.result['input_mask'] = self.input_mask
            self.sample('input')
        if self.stage < 2:
            if self.probe:
                self.result[phase+'Stack'] = self.read(0x100,256).hex()
            self.freeze(phase)
            self.result[phase+'Code'] = self.cmd('disass')[:160]
            self.result['phase'] = 'freeze' if not self.stage else 'refreeze'
        self.stage += 1


class Memory(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def transfer(self):
        v = self.server.vice
        try:
            params = urllib.parse.parse_qs(urllib.parse.urlsplit(self.path).query)
            addr = int(params['address'][0],16)
            writing = self.command=='POST'
            n = int(self.headers['Content-Length'] if writing else params['length'][0])
            if not 0 <= addr < addr+n <= 65536:
                raise ValueError('Invalid memory range')
            if writing:
                advance = v.write(addr, self.rfile.read(n))
                data = b'{"errors":[]}'
            else:
                data = v.read(addr,n)
            if addr in (0x3e0,0x3e8) or writing:
                with (v.folder/'bus.log').open('a') as log:
                    print(self.command,hex(addr),n,data[:10].hex(),file=log)
            self.send_response(200)
            self.send_header('Content-Length',str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            self.wfile.flush()
            if writing and advance:
                v.advance()
        except Exception as exc:
            v.error = exc

    do_GET = do_POST = transfer


def launch(args, prg, folder, result):
    with socket.socket() as free:
        free.bind((HOST,0))
        port = free.getsockname()[1]
    crt = bytearray(Path('crates/infra/src/ultimate/freeze/monkey-freeze-09.crt').read_bytes())
    crt[80+0x1ef8:80+0x1f00] = TOKEN
    (folder/'test.crt').write_bytes(crt)
    command = [args.vice, '-default','-warp','-console','+sound','-remotemonitor',
               '-remotemonitoraddress',f'ip4://{HOST}:{port}', '-cartcrt',folder/'test.crt',
               '-logfile',folder/'vice.log']
    helper = Path('target/debug/examples/freeze_pilot').resolve()
    if hasattr(subprocess,'CREATE_NO_WINDOW'):
        helper = helper.with_suffix('.exe')
    params = [prg,folder/'image.mfreeze']
    if args.cold_from:
        # Use only the original checked game candidate. Never cold boot
        # the raw diagnostic image or substitute a pre-existing user save.
        import shutil
        source = args.cold_from / result['sha256'] / 'candidate.mfreeze'
        if not source.is_file():
            result['unavailable'] = 'No matching candidate from live capture'
            return
        reference = folder / result['sha256'] / 'Slot1_pilot.mfreeze'
        reference.parent.mkdir()
        shutil.copyfile(source, reference)
        result['candidate_sha256'] = hashlib.sha256(reference.read_bytes()).hexdigest()
    elif args.references:
        with args.references.open(encoding='utf-8-sig') as f:
            paths = [Path(r['path']) for r in csv.DictReader(f) if r['sha256']==result['sha256']
                     and r['file'].startswith('Slot') and r['preflight']=='Eligible']
        reference = max(paths,key=lambda p:p.name.split('_',1)[1])
    if args.references or args.cold_from:
        params.append(reference)
        if args.live_reference:
            result['live_reference'] = reference.name
            params.append('--live-reference')
        elif args.profile_only:
            result['profile'] = reference.name
            params.append('--profile-only')
        else:
            result['cold'] = reference.name
            prepared = subprocess.run([helper,'1',*params,folder/'test.crt'],capture_output=True,
                                      encoding='utf8',errors='replace',timeout=20)
            if prepared.returncode:
                reason = prepared.stderr.strip()
                if prepared.returncode == 1 and reason.startswith('Error: '):
                    result['cold_block'] = reason[7:].strip('"')
                    return
                raise RuntimeError('Cold preparation failed '+reason[:300])
            if args.cold_reload:
                result['cold_reload'] = reference.name
                params.append('--cold-reload')
    with (folder/'output.log').open('wb') as log:
        proc = subprocess.Popen(command, stdout=log, stderr=log, creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
        try:
            for _ in range(80):
                if proc.poll() is not None:
                    raise RuntimeError('VICE exited at startup')
                try:
                    sock = socket.create_connection((HOST,port),timeout=.2)
                    break
                except OSError:
                    time.sleep(.05)
            else:
                raise RuntimeError('VICE monitor unavailable')
            with sock, http.server.HTTPServer((HOST,0),Memory) as server:
                sock.settimeout(3)
                server.timeout = .04
                server.vice = v = Vice(sock,folder,result)
                v.startup = args.startup
                v.seconds = args.seconds
                v.irq_steps = args.irq_steps
                result['irq_steps'] = args.irq_steps
                result['startup'] = args.startup
                v.probe = args.probe or bool(args.seconds)
                v.breakpoint = args.breakpoint
                v.input_mask = args.input_mask
                time.sleep(.45)
                # Under parallel load the initial prompt may arrive seconds
                # after connection. Consume the full register reply before
                # requesting memory instead of guessing from a quiet socket.
                sock.settimeout(8)
                greeting = v.cmd('r')
                if '.;' not in greeting:
                    greeting += v.prompt()
                if '.;' not in greeting:
                    raise RuntimeError('Missing VICE startup registers')
                sock.settimeout(3)
                for _ in range(16):
                    if 'cold' in result and TOKEN in v.read(256,256):
                        break
                    if v.read(0xcff0,8)==TOKEN and 'ready.' in v.cmd('screen').lower():
                        break
                    v.run(.1)
                else:
                    raise RuntimeError('Cartridge BASIC startup failed')
                result['phase']='upload'
                with (folder/'transfer.log').open('wb') as trace:
                    env = os.environ.copy()
                    env.pop('MONKEY_PILOT_PAUSE', None)
                    if args.pause:
                        for path in args.pause:
                            prior = json.loads(path.with_name('result.json').read_text(encoding='utf8'))
                            if prior['sha256'] == result['sha256']:
                                env['MONKEY_PILOT_PAUSE'] = str(path.resolve())
                                result['fixture'] = str(path)
                                result['fixtureEvidence'] = prior['launchEvidence']
                                (folder/'launch.json').write_text(json.dumps(prior['launchEvidence']), encoding='ascii')
                                break
                        else:
                            raise RuntimeError('No matching pilot pause')
                    if args.strict:
                        env['MONKEY_PILOT_STRICT']='1'
                    worker = subprocess.Popen([helper,str(server.server_port),*params],
                                              stdout=trace,stderr=trace,env=env)
                    try:
                        deadline = time.monotonic()+40+4*args.seconds
                        while worker.poll() is None:
                            server.handle_request()
                            if v.error:
                                raise v.error
                            if time.monotonic()>deadline:
                                raise TimeoutError('Transfer timed out')
                    finally:
                        if worker.poll() is None:
                            worker.kill()
                        worker.wait()
                result['trace'] = (folder/'transfer.log').read_text(encoding='utf8')
                if args.strict and 'Strict application restore' not in result['trace'] and not worker.returncode:
                    raise RuntimeError('Rebuild the strict freeze_pilot helper')
                result['application'] = next((line for line in result['trace'].splitlines()
                    if line.startswith('Application check')), 'Application check unavailable')
                if 'Application restore PC=' in result['trace'] and not worker.returncode and v.stage == 3:
                    result['application_restore'] = True
                if worker.returncode or v.stage != 3:
                    result['failure'] = result['trace'].strip().splitlines()[-1]
                else:
                    result['phase']='complete'
        finally:
            if proc.poll() is None:
                proc.terminate()
            proc.wait()


def main():
    if hasattr(sys.stdout, 'reconfigure'):
        sys.stdout.reconfigure(errors='backslashreplace')
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('vice', type=Path)
    ap.add_argument('collection', type=Path)
    ap.add_argument('--pause', type=Path, action='append',
                    help='Replay a trusted pilot image.mfreeze with adjacent result.json (repeat per PRG)')
    ap.add_argument('--jobs', type=int, default=1)
    ap.add_argument('--input-mask',type=int,choices=range(1,32),help='Pulse CIA1 port A after restore (4 left, 16 fire)')
    ap.add_argument('--start', type=int, default=1)
    ap.add_argument('--only', type=int, nargs='+')
    ap.add_argument('--references',type=Path,help='Cold boot the latest matching eligible slot from snapshot CSV')
    ap.add_argument('--strict',action='store_true',help='Require checked application restore and at least 30 PAL seconds per stage')
    ap.add_argument('--seconds', type=int, default=30, choices=range(0,301), metavar='0..300',
                    help='PAL seconds of activity checks after resume and restore (0 for short pilot)')
    ap.add_argument('--probe',action='store_true',help='Also probe KERNAL reset and NMI activity')
    ap.add_argument('--breakpoint',type=lambda s:int(s,16),default=0xfce2)
    ap.add_argument('--irq-steps', type=int, default=30, help='Instructions to step after the IRQ vector fetch before requesting freeze')
    ap.add_argument('--startup',type=float,default=1.05,help='Warp wait before sampling the initial screen')
    ap.add_argument('--cold-from', type=Path, help='Use fresh pilot candidates grouped by PRG SHA-256')
    ap.add_argument('--cold-reload',action='store_true',help='Cold start, reload the same reference on the first freeze, then refreeze and resume')
    ap.add_argument('--live-reference',action='store_true',help='Require a checked live restore from the reference slot')
    ap.add_argument('--profile-only',action='store_true',help='Launch PRG but use matched reference Timer B release mode')
    ap.add_argument('--end', type=int, default=50)
    ap.add_argument('--output', type=Path, default=Path('target/pilot'))
    args = ap.parse_args()
    if not 1 <= args.irq_steps <= 256:
        ap.error('--irq-steps must be between 1 and 256')
    if args.pause and (args.references or not args.strict):
        ap.error('--pause requires --strict and a normal PRG launch')
    if args.strict and args.seconds < 30:
        ap.error('Strict mode requires at least 30 seconds')
    if args.cold_from:
        if args.references or args.pause:
            ap.error('--cold-from requires an isolated live pilot')
        args.cold_reload = True
    if args.cold_reload and (not (args.references or args.cold_from) or not args.strict or args.live_reference or args.profile_only):
        ap.error('--cold-reload requires --strict and either --references or --cold-from')
    if args.live_reference and (not args.references or args.profile_only):
        ap.error('--live-reference requires --references without --profile-only')
    names = Path(__file__).with_suffix('.txt').read_text(encoding='utf8').splitlines()
    args.output.mkdir(parents=True,exist_ok=True)
    def test(index):
        name = names[index-1]
        prg = args.collection/(name+'.prg')
        folder = Path(tempfile.mkdtemp(prefix=f'{index:02}-',dir=args.output)).resolve()
        result = dict(index=index,name=name,strict=args.strict,seconds=args.seconds,sha256=hashlib.sha256(prg.read_bytes()).hexdigest(),phase='boot')
        try:
            launch(args,prg,folder,result)
        except Exception as exc:
            result['adapter_error']=repr(exc)
            if (folder/'transfer.log').exists():
                result['trace']=(folder/'transfer.log').read_text(encoding='utf8',errors='replace')
        if (folder/'candidate.mfreeze').is_file():
            result['capture_sha256'] = hashlib.sha256((folder/'candidate.mfreeze').read_bytes()).hexdigest()
        (folder/'result.json').write_text(json.dumps(result,indent=2),encoding='utf8')
        print(index,name,result['phase'],result.get('adapter_error',result.get('failure','')),flush=True)
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        list(pool.map(test,args.only or range(args.start,args.end+1)))


if __name__=='__main__':
    main()
