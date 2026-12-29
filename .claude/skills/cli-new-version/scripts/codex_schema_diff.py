"""Compares two codex app-server v2 schema bundles for gate V1.

usage: python -I codex_schema_diff.py <old.schemas.json> <new.schemas.json>

Prints the SHA-256 of the new bundle, the definitions added and removed, and every definition that
the read calls reach and that changed. Exit 0: the read definitions are identical. Exit 1: not.
"""
import hashlib
import json
import re
import sys

# What AI Quota sends and reads: initialize, account/read, account/rateLimits/read.
ROOTS = ['InitializeParams', 'GetAccountParams', 'GetAccountResponse',
         'GetAccountRateLimitsResponse']
REF = re.compile(r'"#/definitions/(?:v2/)?([^"]+)"')


def load(path):
    with open(path, 'rb') as f:
        raw = f.read()
    return hashlib.sha256(raw).hexdigest(), json.loads(raw)['definitions']


def reach(defs):
    seen, todo = set(), list(ROOTS)
    while todo:
        name = todo.pop()
        if name in seen:
            continue
        seen.add(name)
        todo += REF.findall(json.dumps(defs.get(name, {})))
    return seen


if len(sys.argv) != 3:
    sys.exit(__doc__)
(_, old), (sha, new) = load(sys.argv[1]), load(sys.argv[2])
used = reach(old) | reach(new)
changed = sorted(n for n in used if n not in old or n not in new or old[n] != new[n])
print('new bundle SHA-256:', sha)
print('added:', sorted(set(new) - set(old)))
print('removed:', sorted(set(old) - set(new)))
print(f'read definitions: {len(used)}, changed or missing: {changed}')
sys.exit(1 if changed else 0)
