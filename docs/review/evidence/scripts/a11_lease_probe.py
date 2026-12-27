"""A11 counter-review probe, temporary folders only: the spawn-to-first-open gap, the lease, no-replace."""
import ctypes, os, subprocess, sys, tempfile, time
from ctypes import wintypes as w

k = ctypes.WinDLL("kernel32", use_last_error=True)
k.CreateFileW.restype = w.HANDLE
k.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, w.LPVOID, w.DWORD, w.DWORD, w.HANDLE]
k.CloseHandle.argtypes = [w.HANDLE]
WT = 8  # MOVEFILE_WRITE_THROUGH, no REPLACE_EXISTING


def move(a, b):
    ok = k.MoveFileExW(a, b, WT)
    return "moved" if ok else f"refused, error {ctypes.get_last_error()}"


def lease(d):
    # FILE_READ_ATTRIBUTES would not take part in sharing; use FILE_LIST_DIRECTORY.
    h = k.CreateFileW(d, 1, 7, None, 3, 0x02000000, None)
    assert h != w.HANDLE(-1).value
    return h


def profile(base, name):
    d = os.path.join(base, name)
    os.makedirs(os.path.join(d, "g1"))
    open(os.path.join(d, "g1", "auth.txt"), "w").write("synthetic")
    return d


CHILD = ("import os,time;time.sleep(1.5);"
         "p=os.path.join(os.environ['CODEX_HOME'],'auth.txt');"
         "print('child found its login' if os.path.isfile(p) else 'child LOST its login')")

with tempfile.TemporaryDirectory(prefix="aq-a11-") as t:
    for leased in (False, True):
        d = profile(t, f"p{int(leased)}")
        g1 = os.path.join(d, "g1")
        h = lease(g1) if leased else None
        c = subprocess.Popen([sys.executable, "-I", "-c", CHILD], env={**os.environ, "CODEX_HOME": g1},
                             cwd=t, stdout=subprocess.PIPE, text=True)
        time.sleep(0.4)
        print(f"child spawned, nothing opened yet, lease={leased}:", move(d, d + ".deleting"))
        print("   ", c.communicate()[0].strip())
        if h:
            k.CloseHandle(h)
            print("    after the child ended and the lease closed:", move(d, d + ".deleting"))
    d = profile(t, "dst")
    os.mkdir(d + ".deleting")
    print("no-replace move onto an existing EMPTY folder:", move(d, d + ".deleting"))
