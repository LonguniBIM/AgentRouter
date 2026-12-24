"""Checks around the Owner-run Antigravity Add of M5 (PLAN 5.6 M5 exit; SPEC 5.6 section 5.3).

The Owner signs in; this script only looks. It never reads a token file (names and sizes only),
never reads Credential Manager secrets (target names only), and shows every e-mail and every
account key as <acct:sha8>: the first 8 hex digits of SHA-256 of the trimmed, lower-cased e-mail,
which is also the start of the app's key `Antigravity:agy-<sha256>`.

usage (PowerShell, from the repository root):
  python -I scripts/m5/agy_add_check.py before   # the data root is new; version; default login
  python -I scripts/m5/agy_add_check.py after    # catalog, g1 files, profile and default logins

The data root comes from AQ_DATA_ROOT and must be a new test folder such as D:\\aq-test\\m5-add.
The folders D:\\aq-test\\v10-iso, D:\\aq-test\\v10-164 and D:\\aq-accounts\\agy-3 are refused.
Only `agy --version` and `agy login --status` are run.
"""
import hashlib
import os
import re
import sqlite3
import subprocess
import sys

sys.stdout.reconfigure(encoding='utf-8')
AGY = os.path.join(os.environ['LOCALAPPDATA'], 'agy', 'bin', 'agy.exe')
VAR = 'AGY_CLI_FORCE_FILE_TOKEN_STORAGE'
EMAIL = re.compile(r'[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}')
IN_USE = [r'D:\aq-test\v10-iso', r'D:\aq-test\v10-164', r'D:\aq-accounts\agy-3']


def sha8_email(e):
    return hashlib.sha256(e.strip().lower().encode()).hexdigest()[:8]


KEY = re.compile(r'(?:Antigravity:)?agy-([0-9a-f]{64})')


def mask(s):
    s = KEY.sub(lambda m: '<acct:' + m.group(1)[:8] + '>', s)
    return EMAIL.sub(lambda m: '<acct:' + sha8_email(m.group(0)) + '>', s)


def mask_key(k):
    m = re.fullmatch(r'Antigravity:agy-([0-9a-f]{64})', k or '')
    return '<acct:' + m.group(1)[:8] + '>' if m else '<not an agy key>'


def root():
    r = os.environ.get('AQ_DATA_ROOT')
    if not r:
        sys.exit('set AQ_DATA_ROOT to the new test data root, e.g. D:\\aq-test\\m5-add')
    n = os.path.normcase(os.path.abspath(r))
    local = os.path.normcase(os.path.join(os.environ['LOCALAPPDATA'], 'AI-Quota'))
    if n == local or any(n == os.path.normcase(p) for p in IN_USE):
        sys.exit('refused: that folder is in use by the installed app')
    return r


def status(user_profile, isolated):
    env = dict(os.environ)
    env.pop(VAR, None)
    env['USERPROFILE'] = user_profile
    if isolated:
        env[VAR] = 'true'
    p = subprocess.run([AGY, 'login', '--status'], env=env, capture_output=True, text=True,
                       timeout=60, stdin=subprocess.DEVNULL)
    out = (p.stdout + p.stderr).strip().splitlines()
    first = mask(out[0]) if out else ''
    return p.returncode, first


def version():
    p = subprocess.run([AGY, '--version'], capture_output=True, text=True, timeout=60,
                       stdin=subprocess.DEVNULL)
    return p.stdout.strip()


def files(base):
    for d, _, fs in os.walk(base):
        for f in fs:
            p = os.path.join(d, f)
            print(f'    {os.path.relpath(p, base)}  ({os.path.getsize(p)} B)')


def before():
    r = root()
    if os.path.exists(r) and os.listdir(r):
        sys.exit(f'{r} is not empty: use a new folder')
    print(f'data root: {r} (new)')
    print(f'agy --version: {version()}')
    code, line = status(os.environ['USERPROFILE'], False)
    print(f'default login: exit {code}: {line}')


def after():
    r = root()
    db = os.path.join(r, 'state.db')
    con = sqlite3.connect(f'file:{db}?mode=ro', uri=True)
    print(f'agy --version: {version()}')
    rows = con.execute("SELECT id, provider, kind, stable_identity, label, active_generation "
                       "FROM account WHERE provider = 'antigravity' ORDER BY id").fetchall()
    for id_, prov, kind, ident, label, gen in rows:
        print(f'account {id_} ({label}): {kind}, key {mask_key(ident)}, active g{gen}')
        for n, promoted in con.execute("SELECT n, promoted_at IS NOT NULL FROM generation "
                                       "WHERE account_id = ? ORDER BY n", (id_,)):
            print(f'  generation g{n}: {"promoted" if promoted else "UNPROMOTED"}')
        g = os.path.join(r, 'profiles', 'agy', id_, f'g{gen}')
        print(f'  files in {g} (names and sizes only):')
        files(g)
        code, line = status(g, True)
        print(f'  profile run in g{gen}: exit {code}: {line}')
        code, line = status(g, False)
        print(f'  g{gen} without the variable: exit {code}: {line}')
    for unit, grp, st, ver in con.execute(
            "SELECT unit, grp, attempt_status, cli_version FROM unit_state "
            "WHERE provider = 'antigravity' ORDER BY unit, grp"):
        print(f'published: {mask(unit)} / {grp or "-"}: {st} (agy {ver})')
    rev = con.execute('SELECT revision FROM catalog').fetchone()[0]
    print(f'catalog.revision: {rev}')
    code, line = status(os.environ['USERPROFILE'], False)
    print(f'default login now: exit {code}: {line}')
    p = subprocess.run(['icacls', os.path.join(r, 'profiles')], capture_output=True, text=True)
    me = os.environ.get('USERNAME', '').lower()
    print('profiles ACL (principals shown as <me> or <other>):')
    for l in p.stdout.splitlines():
        m = re.search(r'(\S+):(\(.*)$', l.strip())
        if m:
            who = '<me>' if m.group(1).lower().endswith('\\' + me) else '<other>'
            print(f'    {who}:{m.group(2)}')


if __name__ == '__main__':
    {'before': before, 'after': after}.get(sys.argv[1] if len(sys.argv) > 1 else '',
                                           lambda: sys.exit(__doc__))()
