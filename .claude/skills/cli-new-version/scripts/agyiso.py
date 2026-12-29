"""Masked agy runner for the V10 login-isolation gate (SPEC 5.5 section 3.2, PLAN 5.5 V10).

Emails are replaced by <acct:sha8>; URLs are dropped; token files are never read (names and
sizes only). Runs only read-only agy commands, plus `login` when asked.

usage:
  agyiso.py <mode> <agy args...>     mode: default | iso | iso-novar
      default   = the real USERPROFILE, isolation variable removed (the machine's default login)
      iso       = USERPROFILE=<folder> + AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true (a profile run)
      iso-novar = USERPROFILE=<folder> without the variable (must NOT fall back to the default)
  agyiso.py files                    file names and sizes under <folder>
  agyiso.py creds                    Credential Manager targets naming antigravity/gemini
  agyiso.py login                    `agy login` in <folder>; prints the sign-in URL to the log

The folder comes from the AGY_FOLDER environment variable.
"""
import hashlib
import json
import os
import re
import subprocess
import sys

sys.stdout.reconfigure(encoding='utf-8')
AGY = os.path.join(os.environ['LOCALAPPDATA'], 'agy', 'bin', 'agy.exe')
VAR = 'AGY_CLI_FORCE_FILE_TOKEN_STORAGE'
EMAIL = re.compile(r'[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}')
LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'login.log')


def mask(s):
    return EMAIL.sub(lambda m: '<acct:' + hashlib.sha256(m.group(0).strip().lower().encode())
                     .hexdigest()[:8] + '>', s)


def folder():
    f = os.environ.get('AGY_FOLDER')
    if not f:
        sys.exit('set AGY_FOLDER to the test folder')
    if os.path.normcase(os.path.abspath(f)) == os.path.normcase(os.path.expanduser('~')):
        sys.exit('AGY_FOLDER must not be the real home folder')
    return f


def env_for(mode):
    env = dict(os.environ)
    env.pop(VAR, None)
    cwd = None
    if mode in ('iso', 'iso-novar'):
        f = folder()
        os.makedirs(f, exist_ok=True)
        env['USERPROFILE'] = f
        cwd = f
        if mode == 'iso':
            env[VAR] = 'true'
    return env, cwd


def run(mode, args):
    env, cwd = env_for(mode)
    try:
        p = subprocess.run([AGY] + args, env=env, cwd=cwd, capture_output=True, text=True,
                           encoding='utf-8', errors='replace', timeout=60)
    except subprocess.TimeoutExpired:
        print(f'[{mode}] agy {" ".join(args)} -> TIMEOUT')
        return
    print(f'[{mode}] agy {" ".join(args)} -> exit {p.returncode}')
    if args[:1] == ['usage']:
        try:
            j = json.loads(p.stdout)
            for g in j.get('command', {}).get('data', {}).get('groups', []):
                print('  group', g.get('name'), [
                    (b.get('window'), b.get('remaining_fraction'),
                     'reset' if b.get('reset_time') else '-',
                     'disabled' if b.get('disabled') else '')
                    for b in g.get('buckets', [])])
            print('  status', j.get('status'))
            return
        except ValueError:
            pass
    out = re.sub(r'https?://\S+', '<url>', mask((p.stdout + '\n' + p.stderr).strip()))
    print('  ' + '\n  '.join(out.splitlines()[:12]))


def login():
    env, cwd = env_for('iso')
    p = subprocess.Popen([AGY, 'login'], env=env, cwd=cwd, stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT, text=True, encoding='utf-8', errors='replace')
    with open(LOG, 'w', encoding='utf-8') as f:
        for line in p.stdout:
            f.write(mask(line))
            f.flush()
    p.wait()
    with open(LOG, 'a', encoding='utf-8') as f:
        f.write(f'\n[exit {p.returncode}]\n')
    print('exit', p.returncode)


if __name__ == '__main__':
    cmd = sys.argv[1] if len(sys.argv) > 1 else ''
    if cmd == 'files':
        for d, _, fs in os.walk(folder()):
            if '\\cache' in d.lower():
                continue
            for name in fs:
                path = os.path.join(d, name)
                print(' ', os.path.relpath(path, folder()), os.path.getsize(path))
    elif cmd == 'creds':
        o = subprocess.run(['cmdkey', '/list'], capture_output=True, text=True,
                           errors='replace').stdout
        for line in o.splitlines():
            if re.search('antigravity|gemini', line, re.I):
                print(' ', mask(line.strip()))
    elif cmd == 'login':
        login()
    elif cmd in ('default', 'iso', 'iso-novar'):
        run(cmd, sys.argv[2:])
    else:
        sys.exit(__doc__)
