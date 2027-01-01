#!/usr/bin/env python3
"""replay.py CHECKOUT BINARY WORKDIR [--old PLUGINDIR] [--mutate LIST] [--modes LIST] [--jobs N] [FILTER]

Replays the steps of every helper case that calls `begin` or `publish` and compares whole answers:
each call's stdout, stderr and exit code, and after each begin and publish every file left (path,
mode, bytes). The case's own expectations are not read: Perl's answer is the reference.
Modes (who answers begin / publish; every other call is Perl's): nn both native, pn publish native,
np begin native, bn a stage of the old plugin's begin (--old) published natively, against bp.
Mutations of the handoffs, copies and drafts a case writes: none crlf bytes dup multi cut, and
lose-line lose-mark lose-words (the faults Perl plants, in every publish).
A pair that differs is run again (both sides), three times; only one that differs each time counts."""
import concurrent.futures as cf, glob, json, os, re, shutil, subprocess, sys, hashlib, stat, time, threading

a = sys.argv[1:]
def opt(n, d=None):
    if n in a:
        i = a.index(n); v = a[i + 1]; del a[i:i + 2]; return v
    return d
OLD = opt('--old'); MUT = opt('--mutate', 'none').split(','); JOBS = int(opt('--jobs', '4'))
MODES = opt('--modes', 'nn,pn,np' + (',bn' if OLD else '')).split(',')
REPO, BIN, WORK = map(os.path.abspath, a[:3]); FILTER = re.compile(a[3] if len(a) > 3 else '.')
T0 = int(time.time())
BRAND = json.load(open(f'{REPO}/plugin/.claude-plugin/plugin.json'))['name']
SID = '11111111-2222-4333-8444-555555555555'
SECRETS = {e['id']: ''.join(e.get('fragments', [])) for e in json.load(open(f'{REPO}/tests/fixtures/secrets/corpus.json'))['entries']}
HOST = subprocess.run(['perl', '-MSys::Hostname', '-e', 'print hostname'], capture_output=True, text=True).stdout

class Skip(Exception): pass

def stage(src, at):
    if os.path.isdir(at): return
    shutil.copytree(src, at, symlinks=True)
    for m in ('.store-test-stage', '.test-consent-home'): open(f'{at}/{m}', 'w').close()

def sub(s, V):
    s = re.sub(r'\$SECRET\{([a-z0-9-]+)\}', lambda m: SECRETS[m[1]], s)
    s = s.replace('{{plugin}}', BRAND)
    s = re.sub(r'\$FIXTURES\b', f'{REPO}/tests/fixtures', s)
    s = re.sub(r'\$(?:FOREIGN|DEAD)_PID\{(\d+)\}', r'\1', s)
    s = re.sub(r'\$\{([A-Z_0-9]+)\}', lambda m: V.get(m[1], m[0]), s)
    return re.sub(r'\$([A-Z][A-Z0-9_]*)', lambda m: V.get(m[1], m[0]), s)

def deep(x, V):
    if isinstance(x, str):
        m = re.fullmatch(r'\$(?:FOREIGN|DEAD)_PID\{(\d+)\}', x)
        return int(m[1]) if m else sub(x, V)
    if isinstance(x, list): return [deep(y, V) for y in x]
    if isinstance(x, dict): return {sub(k, V): deep(v, V) for k, v in x.items()}
    return x

enc = lambda x: json.dumps(x, ensure_ascii=False, separators=(',', ':'), sort_keys=True)
ITEM = re.compile(rb'(?m)^- ([UDX])-(\d+): (.*)$')

def mutate(how, path, data, V):
    if how in ('none',) or how.startswith('lose-') or not path.endswith('.md'): return data
    if not (path.startswith(V['ROOT']) or path.endswith('/body.md')): return data
    draft = path.endswith('/body.md')
    if how == 'crlf': return data.replace(b'\n', b'\r\n')
    if how == 'bytes':
        # an odd byte, a letter of several bytes and wide marks, in every other ledger line
        n = [0]
        def f(m):
            n[0] += 1
            k = n[0] % 4
            t = m[3]
            if k == 1: t = t.replace(b'the ', b'th\xff\xc3\xa9 ', 1) if b'the ' in t else t + b' \xff\xfe'
            if k == 2: t = t + ' \u00e9\u212a \u2003\ufb01'.encode()
            if k == 3: t = t.replace(b'"', '\u201c'.encode(), 1).replace(b'"', '\u201d'.encode(), 1)
            return b'- %s-%s: %s' % (m[1], m[2], t)
        return ITEM.sub(f, data)
    if how == 'dup':   # each item twice, the second in other words
        return ITEM.sub(lambda m: m[0] + b'\n- %s-0%s: ' % (m[1], m[2]) + (b'"another thing" \xe2\x80\x94 scope paint' if m[1] == b'U' else b'another thing \xe2\x80\x94 because of paint'), data)
    if how == 'multi':   # lines of several ids, ranges and marks inside lines
        add = b'- U-1, U-2: "both of them" \xe2\x80\x94 scope a\n- U-3..U-5: done \xc2\xb7 U-7: done\n- D-1 and D-3: one text \xe2\x80\x94 because b; superseded: X-1 by D-3\n' if not draft \
            else b'- U-2, U-1: status done\n- D-3: one text \xe2\x80\x94 because c\n- Superseded: U-3, U-4 by U-1 (2026-10-21 10:00 +0300)\n'
        m = re.search(rb'(?m)^## User constraints.*\n', data)
        return data[:m.end()] + add + data[m.end():] if m else data
    if how == 'cut' and not draft: return data[:max(0, len(data) - 40)]
    return data

def write(p, data, mode=None):
    if not p.startswith(WORK + '/w/'): raise Skip('a path outside the case: ' + p)   # a name no call gave
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, 'wb') as f: f.write(data)
    if mode: os.chmod(p, int(str(mode), 8))

def git(V, *w, cwd=None):
    e = dict(HOME=V['HOME'], PATH='/usr/bin:/bin', GIT_CONFIG_NOSYSTEM='1', GIT_AUTHOR_NAME='T', GIT_AUTHOR_EMAIL='t@example.invalid',
             GIT_COMMITTER_NAME='T', GIT_COMMITTER_EMAIL='t@example.invalid', GIT_AUTHOR_DATE='2026-10-20T10:00:00+0000', GIT_COMMITTER_DATE='2026-10-20T10:00:00+0000')
    r = subprocess.run(['git', *w], cwd=cwd, env=e, capture_output=True, text=True)
    if r.returncode: raise Skip('git ' + ' '.join(w) + r.stderr[:200])
    return r.stdout.rstrip()

def iso_ts(s): import datetime as d; return d.datetime.fromisoformat(s).timestamp()

def setup(x, V, c, cdir, how):
    x = deep(x, V)
    if 'write' in x:
        if 'json' in x: t = enc(x['json']) + '\n'
        elif 'jsonl' in x:
            if 'jsonl_pad' in x or 'jsonl_repeat' in x: raise Skip('jsonl_pad')
            t = ''.join(enc(r) + '\n' for r in x['jsonl'])
        elif 'content_parts' in x: t = ''.join(y if isinstance(y, str) else y['text'] * y['count'] for y in x['content_parts'])
        elif 'content' in x: t = x['content']
        elif 'bytes' in x: t = ('x' * 63 + '\n') * (x['bytes'] // 64)
        else: t = x.get('text', '')
        mode = x.get('mode') or ('0600' if 'content' in x or 'content_parts' in x else None)
        write(x['write'], mutate(how, x['write'], t.encode(), V), mode)
    elif 'repo' in x and isinstance(x['repo'], dict):
        r, d = x['repo'], x['at']; os.makedirs(d, exist_ok=True)
        git(V, 'init', '-q', '-b', r.get('base', 'main'), cwd=d)
        for cm in r.get('commits') or [dict(files={'README.md': 'seed\n'}, msg='seed')]:
            for f, t in sorted(cm.get('files', {}).items()): write(f'{d}/{f}', t.encode())
            git(V, 'add', '-A', cwd=d); git(V, 'commit', '-q', '--allow-empty', '-m', cm.get('msg', 'commit'), cwd=d)
        if r.get('branch') and r['branch'] != r.get('base', 'main'): git(V, 'checkout', '-q', '-b', r['branch'], cwd=d)
        if r.get('ignored'):
            write(f'{d}/.gitignore', ('\n'.join(r['ignored']) + '\n').encode()); git(V, 'add', '.gitignore', cwd=d); git(V, 'commit', '-q', '-m', 'ignore', cwd=d)
        for k in ('dirty', 'untracked'):
            for f, t in sorted((r.get(k) or {}).items()): write(f'{d}/{f}', t.encode())
    elif 'git' in x:
        o = git(V, *x['git'], cwd=x.get('cwd', V['TMP']))
        if x.get('var'): V[x['var']] = o
    elif 'mkdir' in x: os.makedirs(x['mkdir'], exist_ok=True); x.get('mode') and os.chmod(x['mkdir'], int(x['mode'], 8))
    elif 'symlink' in x: os.makedirs(os.path.dirname(x['symlink']), exist_ok=True); os.symlink(x['to'], x['symlink'])
    elif 'rename' in x and not os.path.lexists(x['rename']): pass
    elif 'rename' in x: os.makedirs(os.path.dirname(x['to']), exist_ok=True); os.rename(x['rename'], x['to'])
    elif 'touch' in x: t = iso_ts(x['at']); os.utime(x['touch'], (t, t))
    elif 'age' in x: t = T0 - 60 * x.get('minutes', 0); os.utime(x['age'], (t, t))
    elif 'stub' in x: write(f"{x.get('dir', V['TMP'] + '/bin')}/{x['stub']}", ('#!/bin/sh\n' + x.get('script', 'exit 0') + '\n').encode(), '0755')
    elif 'copy' in x:
        src = next((p for p in (x['copy'], f"{cdir}/{x['copy']}", f"{REPO}/tests/fixtures/{x['copy']}") if os.path.isabs(p) and os.path.isfile(p)), None)
        if not src: raise Skip('copy ' + x['copy'])
        t = open(src, 'rb').read()
        write(x['to'], sub(t.decode(), V).encode() if x.get('subst') else t, x.get('mode', '0600'))
    elif 'fixture_setup' in x:
        for y in json.load(open(next(p for p in (f"{cdir}/setups/{x['fixture_setup']}", f"{REPO}/tests/fixtures/setups/{x['fixture_setup']}", f"{REPO}/tests/fixtures/setups/{x['fixture_setup']}.json") if os.path.isfile(p))))['setup']: setup(y, V, c, cdir, how)
    elif 'bigfile' in x:
        write(x['bigfile'], (x.get('fill', 'b').encode() * (x.get('bytes', 0) // len(x.get('fill', 'b').encode()) + 1))[:x.get('bytes', 0)] + x.get('tail', '').encode())
    elif 'sha_tag' in x: V[x.get('var', 'TAG')] = hashlib.sha256(x['sha_tag'].encode()).hexdigest()[:8]
    elif 'paths' in x:
        f = f"{V['WATCH']}/{x.get('sid') or V['SID']}/paths.jsonl"; os.makedirs(os.path.dirname(f), exist_ok=True)
        with open(f, 'a') as h:
            for p in x['paths']: h.write(enc(dict(v=1, ts='2026-10-21T10:00:00+03:00', ev='path', actor='main', writer='mod', path=p, tool='Bash')) + '\n')
    else: raise Skip('setup ' + ','.join(x))

TIMES = re.compile(rb'20(?:2[7-9]|[3-9]\d)-\d\d-\d\d[T ]\d\d:\d\d(?::\d\d(?:\.\d+)?)?(?: ?[+-]\d\d:?\d\d|Z)?')
def mask(b, nonces):
    for i, n in enumerate(nonces): b = b.replace(n.encode(), b'NONCE%03d' % i)
    b = TIMES.sub(b'REALTIME', b)
    b = re.sub(rb'"(pid|ino|ms)":\d+', rb'"\1":N', b)
    # Perl differs from itself in these: the real time in a stem, the program's own time in the queue's key, the temp name of a
    # write that failed, the nonce a hook draws
    b = re.sub(rb'20(?:2[7-9]|[3-9]\d)-\d\d-\d\d_\d\d-\d\d-\d\d', b'REALSTEM', b)
    b = re.sub(rb'\|\d{10}\|', b'|MTIME|', b)
    b = re.sub(rb'\.publish-\d+-\d+', b'.publish-TMP', b)
    b = re.sub(rb'( v1 n=|/afk-compact n=)[0-9a-f]{8}\b', rb'\1HOOK', b)
    return re.sub(rb'anon-?[0-9a-f]{4,16}', b'ANON', b)

def tree(V, nonces):
    # a sum of a file that holds a drawn nonce is no same sum twice: named by its file, when it is that file's
    out, sums = {}, {}
    for top, ds, fs in os.walk(V['TMP']):
        ds[:] = sorted(d for d in ds if d not in ('.git', 'plugin'))
        for n in ds + fs:
            p = f'{top}/{n}'; m = os.lstat(p); rel = mask(os.fsencode(p[len(V['TMP']):]), nonces)
            if re.search(rb'/(trace-|tmpdir/)', rel): continue
            if stat.S_ISLNK(m.st_mode): v = ('link', mask(os.fsencode(os.readlink(p)), nonces))
            elif stat.S_ISDIR(m.st_mode): v = ('dir', oct(m.st_mode & 0o7777))
            elif stat.S_ISREG(m.st_mode):
                try: 
                    raw = open(p, 'rb').read(); v = ('file', oct(m.st_mode & 0o7777), mask(raw, nonces))
                    h = hashlib.sha256(raw).hexdigest().encode(); sums[h] = min(sums.get(h, b'~'), b'SUM(' + rel + b')')
                except OSError: v = ('closed', oct(m.st_mode & 0o7777))
            else: v = ('special',)
            out[rel] = v
    hexes = re.compile(rb'\b[0-9a-f]{64}\b')
    # a work tree that holds an exported handoff has its drawn nonce in the tree's hash: no same hash twice
    if any(v[0] == 'file' and b'NONCE0' in v[2] and not k.startswith(b'/home/') for k, v in out.items()):
        out = {k: (*v[:2], re.sub(rb'"work_hash":"[0-9a-f]{64}"', b'"work_hash":"H"', v[2])) if v[0] == 'file' else v for k, v in out.items()}
    return {k: (*v[:2], hexes.sub(lambda m: sums.get(m[0], m[0]), v[2])) if v[0] == 'file' else v for k, v in out.items()}

def jpath(d, p):
    for k in p.split('.'):
        d = d.get(k) if isinstance(d, dict) else d[int(k)] if isinstance(d, list) and k.isdigit() and int(k) < len(d) else None
    return d if not isinstance(d, (dict, list)) else None

COUNT = dict(native=0, perl=0); LOCK = threading.Lock()
def play(c, cdir, at, mode, how):
    """-> [(label, exit, out, err, tree or None)...]"""
    if os.path.isdir(at):
        subprocess.run(['chmod', '-R', 'u+rwx', at]); shutil.rmtree(at)
    os.makedirs(f'{at}/home'); os.makedirs(f'{at}/tmpdir')
    V = dict(TMP=at, HOME=f'{at}/home', SID=c.get('sid', SID), PLUGIN=f'{WORK}/plugin', FIX=f'{REPO}/tests/fixtures', CASE=cdir, BRAND=BRAND, HOST=HOST,
             LSTART1='Thu Jan  1 00:00:00 2026', RUNNER_LSTART='Thu Jan  1 00:00:00 2026', RUNNER_PID=str(os.getpid()))
    V['SID8'] = V['SID'][:8]; V['STORE'] = f"{V['PLUGIN']}/scripts/{BRAND}-store"; V['PLUGIN_PARENT'] = WORK
    V['PLUGIN_VERSION'] = json.load(open(f"{V['PLUGIN']}/.claude-plugin/plugin.json"))['version']
    V['LAUNCH_ENV'] = BRAND.upper().replace('-', '_') + '_LAUNCH'
    ce = c.get('env', {})
    st = f"{V['HOME']}/.local/state/{BRAND}"
    V['LEGACY'] = f"{V['HOME']}/.claude/handoffs"; V['LEGACY_DISP'] = f"{V['HOME']}/.claude/trash-staging"
    g = lambda k, d: sub(ce[k], V) if ce.get(k) is not None else d
    V['ROOT'] = g('CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT', f'{st}/handoffs'); V['WATCH'] = g('CLAUDE_PLUGIN_OPTION_LOG_DIR', f"{V['ROOT']}/.watch")
    V['DISP'] = g('CLAUDE_PLUGIN_OPTION_DISPOSABLE_ROOT', f'{st}/disposable')
    V.update(deep(c.get('vars', {}), V))
    steps = c['steps'] if c.get('steps') else [dict(c, then=None)] + (c.get('then') or [])
    if ce.get('STORE_HELPER') == 'perl': raise Skip('Perl only')
    nonces, seen = [], []
    for i, s in enumerate(steps):
        now = s.get('now') or c.get('now'); V['TODAY'] = (now or '')[:10]
        for o in ([c.get('options')] if i == 0 else []) + [s.get('options')]:
            if not isinstance(o, dict): continue
            f = f"{V['HOME']}/.claude/settings.json"
            d = json.load(open(f)) if os.path.isfile(f) else {}
            d.setdefault('pluginConfigs', {}).setdefault(f'{BRAND}@m', {}).setdefault('options', {}).update(deep(o, V))
            write(f, (enc(d) + '\n').encode(), '0600')
        for x in s.get('setup') or []: setup(x, V, c, cdir, how)
        if s.get('lib') or s.get('risk_corpus'): continue
        if not s.get('argv') and not s.get('exec'):
            s = {k: v for k, v in s.items() if k not in ('name', 'expect', 'options', 'setup', 'note', 'needs')}
            if s: setup(s, V, c, cdir, how)
            continue
        if s.get('parallel') or s.get('parallel_inputs') or s.get('kill_after_ms'): raise Skip('parallel')
        e = dict(PATH=':'.join([sub(p, V) for p in c.get('path_prepend', []) + s.get('path_prepend', [])] + ['/usr/bin', '/bin', '/usr/sbin', '/sbin']),
                 HOME=V['HOME'], TMPDIR=f'{at}/tmpdir', TZ=s.get('tz') or c.get('tz') or 'UTC', STORE_TEST_MODE='1', STORE_HELPER='perl',
                 STORE_TEST_CLAUDE_PID='424242:Tue Oct 21 09:00:00 2026')
        if now: e['STORE_TEST_NOW'] = now
        if c.get('tmp_base') == 'repo': e['STORE_TEST_EPHEMERAL_EXEMPT'] = at
        if s.get('argv'):
            av = [sub(w, V) for w in s['argv']]; cmd = av[0]
        else: av = [sub(w, V) for w in s['exec']]; cmd = ''
        if how.startswith('lose-') and cmd == 'publish': e['STORE_TEST_PUBLISH_FAIL'] = how
        for k, v in {**ce, **s.get('env', {})}.items():
            k = sub(k, V)
            if v is None: e.pop(k, None)
            else: e[k] = sub(v, V)
        who = mode['begin publish'.split().index(cmd)] if cmd in ('begin', 'publish') else 'p'
        root = V['PLUGIN'] if who != 'b' else f'{WORK}/plugin-old'
        if cmd: e['STORE_PLUGIN_ROOT'] = root; av = ([BIN] if who == 'n' else ['perl', f'{root}/helper/main.pl']) + av
        if who == 'n': e['STORE_HELPER'] = 'perl'   # a hand-over to Perl is refused, never unseen
        inp = b''
        if 'stdin_json' in s: inp = enc(deep(s['stdin_json'], V)).encode()
        elif 'stdin_text' in s: inp = sub(s['stdin_text'], V).encode()
        elif 'stdin' in s:
            p = next((p for p in (f"{cdir}/{s['stdin']}", f"{REPO}/tests/fixtures/{s['stdin']}") if os.path.isfile(p)), None)
            if not p: raise Skip('stdin')
            inp = sub(open(p, encoding='utf-8').read(), V).encode()
        cwd = sub(s['cwd'], V) if 'cwd' in s else at
        try: r = subprocess.run(av, cwd=cwd, env=e, input=inp, capture_output=True, timeout=300)
        except (FileNotFoundError, NotADirectoryError) as x: raise Skip(str(x))
        if cmd in ('begin', 'publish'):
            with LOCK: COUNT['native' if who == 'n' else 'perl'] += 1
        o = r.stdout
        if cmd == 'begin':
            m = re.search(rb'"nonce":"([0-9a-f]{8})"', o)
            if m and m[1].decode() not in nonces: nonces.append(m[1].decode())
        for k, w in (s.get('capture') or {}).items():
            if w.startswith('json:'):
                try: v = jpath(json.loads(o), w[5:])
                except ValueError: v = None
                if v is not None: V[k] = str(v)
            elif w.startswith('re:'):
                m = re.search(w[3:], o.decode('utf-8', 'replace'), re.M)
                if m: V[k] = m[1]
        seen.append((f"{i + 1} {cmd or 'exec'} {s.get('name', '')}", r.returncode, mask(o, nonces), mask(r.stderr, nonces), tree(V, nonces) if cmd in ('begin', 'publish') else None))
    return seen

ACCEPTED = [0]
def settle(x, y):
    """README's accepted difference: Perl files an empty ledger.md, its MANIFEST row and a warning; taken out of Perl's side."""
    t, o = x[4], y[4]
    if t is None or o is None: return x
    made = [k for k, v in t.items() if re.search(rb'/evidence/[^/]+/ledger\.md\Z', k) and v[0] == 'file' and v[2] == b'' and k not in o]
    if not made: return x
    t = dict(t)
    for k in made:
        ACCEPTED[0] += 1
        d = os.path.dirname(k); m = d + b'/MANIFEST.tsv'; del t[k]
        rows = t[m][2].splitlines(True); left = [l for l in rows if k not in l.split(b'\t')[0]]
        assert len(left) == len(rows) - 1, rows
        if len(left) > 1: t[m] = (*t[m][:2], b''.join(left)); continue
        del t[m]
        for e in (d, os.path.dirname(d)):
            if e not in o and not any(k.startswith(e + b'/') for k in t): del t[e]
    err = re.sub(rb'Use of uninitialized value \$len in numeric lt \(<\) at \S+/skills/util\.pm line \d+\.\n', b'', x[3], count=len(made))
    return (*x[:3], err, t)

def differs(p, n):
    if len(p) != len(n): return f'{len(p)} calls, {len(n)} calls'
    for x, y in zip(p, n):
        x = settle(x, y)
        at = lambda u, v: max(0, next((i for i, (g, h) in enumerate(zip(u, v)) if g != h), 0) - 200) if isinstance(u, bytes) else None
        cut = lambda u, v, x: x[at(u, v):][:900] if isinstance(u, bytes) else x
        bad = [f'  {w}\n    perl   {cut(u, v, u)!r}\n    native {cut(u, v, v)!r}' for w, u, v in zip(('exit', 'stdout', 'stderr'), x[1:4], y[1:4]) if u != v]
        if x[4] is not None and y[4] is not None:
            for k in sorted(set(x[4]) | set(y[4])):
                u, v = x[4].get(k), y[4].get(k)
                if u != v:
                    if u and v and u[0] == v[0] == 'file':
                        q = next((i for i, (g, h) in enumerate(zip(u[2], v[2])) if g != h), min(len(u[2]), len(v[2])))
                        u, v = (u[:2], u[2][max(0, q - 200):q + 300]), (v[:2], v[2][max(0, q - 200):q + 300])
                    bad.append(f'  file {k!r}\n    perl   {u!r:.900}\n    native {v!r:.900}')
        if bad: return f'step {x[0]}\n' + '\n'.join(bad[:8])
    return None

def one(job):
    f, how, n = job
    c = json.load(open(f)); cdir = os.path.dirname(f); at = f'{WORK}/w/c{n}'
    res = []; m = '-'
    try:
        base = {}
        for m in MODES:
            ref = 'bp' if m[0] == 'b' else 'pp'
            for t in range(3):
                if ref not in base or t: base[ref] = play(c, cdir, at, ref, how)
                d = differs(base[ref], play(c, cdir, at, m, how))
                if not d: break
            res.append((m, d, sum(1 for x in base[ref] if x[4] is not None), [x[1] for x in base[ref] if x[4] is not None], ' '.join(f'{x[0].split()[1]}:{x[1]}' for x in base[ref] if x[4] is not None)))
    except Skip as e: return f, how, c['id'], f'SKIP at {m} ' + str(e)[:200], res
    except Exception as e: return f, how, c['id'], f'ERROR {type(e).__name__} {e}'[:400], res
    finally:
        if os.path.isdir(at): subprocess.run(['chmod', '-R', 'u+rwx', at]); shutil.rmtree(at, ignore_errors=True)
    return f, how, c['id'], None, res

def main():
    os.makedirs(f'{WORK}/w', exist_ok=True)
    stage(f'{REPO}/plugin', f'{WORK}/plugin')
    if OLD: stage(OLD, f'{WORK}/plugin-old')
    jobs = []
    for f in sorted(glob.glob(f'{REPO}/tests/helper/cases/**/case.json', recursive=True)):
        c = json.load(open(f)); t = json.dumps(c)
        if ('"publish"' not in t and '"begin"' not in t) or not FILTER.search(c['id']): continue
        if c['id'] == 'AT-P-13': print('SKIP AT-P-13: a Perl that cannot start, where the native helper answers and Perl refuses by design'); continue
        for how in MUT: jobs.append((f, how, len(jobs)))
    tot, same, bad, skip, exits = 0, 0, 0, 0, {}
    with cf.ThreadPoolExecutor(JOBS) as ex:
        for f, how, cid, why, res in ex.map(one, jobs):
            if why: skip += 1; print(f'{why.split()[0]} [{how}] {cid}: {why}', flush=True)
            for m, d, n, xs, calls in res:
                if not d: print(f'SAME [{how}] {m} {cid}: {calls}', flush=True)
                tot += n; same += not d; bad += bool(d)
                for x in xs: exits[x] = exits.get(x, 0) + 1
                if d: print(f'DIFF [{how}] {m} {cid}: {d}', flush=True)
    print(f'# the accepted empty ledger.md: {ACCEPTED[0]} times (each look at it counts)')
    print(f'# {len(jobs)} case runs ({skip} skipped), {same} mode runs the same, {bad} differ; {tot} begin and publish calls compared, exits of Perl {exits}; ran {COUNT}')
    sys.exit(1 if bad else 0)

main()
