#!/usr/bin/env python3
"""CI helper (not shipped): reads one process's memory, CPU time, threads and
handles, on Linux (/proc) and on Windows (kernel32 and psapi through ctypes).
Nothing to install: the Python standard library only.

    snap(pid) -> {"rss": bytes, "peak": bytes, "private": bytes, "cpu_s": seconds,
                  "threads": n, "handles": n}

`rss` is the resident set (Linux) or the working set (Windows); `peak` is the
highest it has been (VmHWM / PeakWorkingSetSize); `private` is memory that only
this process holds (RssAnon / PrivateUsage). `handles` is open files and
sockets on Linux and kernel handles on Windows.
"""
import os
import sys

WINDOWS = sys.platform.startswith("win")


def _linux(pid):
    st = {}
    with open(f"/proc/{pid}/status") as f:
        for line in f:
            k, _, v = line.partition(":")
            st[k] = v.strip()

    def kb(k):
        return int(st.get(k, "0 kB").split()[0]) * 1024

    with open(f"/proc/{pid}/stat") as f:
        parts = f.read().rsplit(")", 1)[1].split()
    tick = os.sysconf("SC_CLK_TCK")
    cpu = (int(parts[11]) + int(parts[12])) / tick
    try:
        handles = len(os.listdir(f"/proc/{pid}/fd"))
    except OSError:
        handles = -1
    pss = 0
    try:
        with open(f"/proc/{pid}/smaps_rollup") as f:
            for line in f:
                if line.startswith("Pss:"):
                    pss = int(line.split()[1]) * 1024
    except OSError:
        pass
    return {
        "rss": kb("VmRSS"),
        "peak": kb("VmHWM"),
        "private": kb("RssAnon"),
        "pss": pss,
        "cpu_s": cpu,
        "threads": int(st.get("Threads", "0")),
        "handles": handles,
    }


def children_linux(pid):
    """Every process whose parent chain reaches pid (not pid itself)."""
    parent = {}
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        try:
            with open(f"/proc/{d}/stat") as f:
                parent[int(d)] = int(f.read().rsplit(")", 1)[1].split()[1])
        except OSError:
            pass
    out, todo = [], [pid]
    while todo:
        p = todo.pop()
        kids = [c for c, pp in parent.items() if pp == p]
        out += kids
        todo += kids
    return out


if WINDOWS:
    import ctypes
    from ctypes import wintypes

    _k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _psapi = ctypes.WinDLL("psapi", use_last_error=True)

    class _PMC(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD),
            ("PageFaultCount", wintypes.DWORD),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
            ("PrivateUsage", ctypes.c_size_t),
        ]

    class _PE32(ctypes.Structure):
        _fields_ = [
            ("dwSize", wintypes.DWORD),
            ("cntUsage", wintypes.DWORD),
            ("th32ProcessID", wintypes.DWORD),
            ("th32DefaultHeapID", ctypes.c_size_t),
            ("th32ModuleID", wintypes.DWORD),
            ("cntThreads", wintypes.DWORD),
            ("th32ParentProcessID", wintypes.DWORD),
            ("pcPriClassBase", wintypes.LONG),
            ("dwFlags", wintypes.DWORD),
            ("szExeFile", wintypes.WCHAR * 260),
        ]

    _k32.OpenProcess.restype = wintypes.HANDLE
    _k32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    _k32.CloseHandle.argtypes = [wintypes.HANDLE]
    _k32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
    _k32.GetProcessHandleCount.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
    _k32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    _k32.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
    _k32.Process32FirstW.argtypes = [wintypes.HANDLE, ctypes.POINTER(_PE32)]
    _k32.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(_PE32)]
    _psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(_PMC), wintypes.DWORD]

    def _processes():
        """(pid, parent pid, thread count) for every process."""
        snap = _k32.CreateToolhelp32Snapshot(2, 0)  # TH32CS_SNAPPROCESS
        out = []
        e = _PE32()
        e.dwSize = ctypes.sizeof(_PE32)
        ok = _k32.Process32FirstW(snap, ctypes.byref(e))
        while ok:
            out.append((e.th32ProcessID, e.th32ParentProcessID, e.cntThreads))
            ok = _k32.Process32NextW(snap, ctypes.byref(e))
        _k32.CloseHandle(snap)
        return out

    def _windows(pid):
        h = _k32.OpenProcess(0x0400 | 0x0010, False, pid)  # QUERY_INFORMATION | VM_READ
        if not h:
            h = _k32.OpenProcess(0x1000, False, pid)  # QUERY_LIMITED_INFORMATION
        if not h:
            raise OSError(f"can't open process {pid}: error {ctypes.get_last_error()}")
        try:
            m = _PMC()
            m.cb = ctypes.sizeof(_PMC)
            if not _psapi.GetProcessMemoryInfo(h, ctypes.byref(m), m.cb):
                raise OSError(f"GetProcessMemoryInfo: error {ctypes.get_last_error()}")
            t = [wintypes.FILETIME() for _ in range(4)]
            _k32.GetProcessTimes(h, *[ctypes.byref(x) for x in t])

            def secs(ft):
                return ((ft.dwHighDateTime << 32) | ft.dwLowDateTime) / 1e7

            hc = wintypes.DWORD(0)
            _k32.GetProcessHandleCount(h, ctypes.byref(hc))
        finally:
            _k32.CloseHandle(h)
        threads = next((n for p, _, n in _processes() if p == pid), 0)
        return {
            "rss": m.WorkingSetSize,
            "peak": m.PeakWorkingSetSize,
            "private": m.PrivateUsage,
            "cpu_s": secs(t[2]) + secs(t[3]),
            "threads": threads,
            "handles": hc.value,
        }

    def children_windows(pid):
        procs = _processes()
        out, todo = [], [pid]
        while todo:
            p = todo.pop()
            kids = [c for c, pp, _ in procs if pp == p and c != p]
            out += kids
            todo += kids
        return out


def snap(pid):
    return _windows(pid) if WINDOWS else _linux(pid)


def children(pid):
    try:
        return children_windows(pid) if WINDOWS else children_linux(pid)
    except Exception:
        return []


def snap_tree(pid):
    """The process and every child it started, added up (peak is the parent's own)."""
    s = snap(pid)
    for c in children(pid):
        try:
            k = snap(c)
        except Exception:
            continue
        for key in ("rss", "private", "cpu_s", "threads", "handles"):
            s[key] += k[key]
        s["children"] = s.get("children", 0) + 1
    return s


def dir_size(path):
    total = 0
    for root, _, files in os.walk(path):
        for f in files:
            try:
                total += os.path.getsize(os.path.join(root, f))
            except OSError:
                pass
    return total


if __name__ == "__main__":
    # procstat.py <pid> [<pid> ...]: one JSON object per process, by pid
    # (a process that has gone is left out).
    import json

    out = {}
    for a in sys.argv[1:] or [str(os.getpid())]:
        try:
            out[a] = snap(int(a))
        except Exception as e:  # noqa: BLE001 - a process may end between listing and reading
            out[a] = {"error": str(e)}
    print(json.dumps(out))
