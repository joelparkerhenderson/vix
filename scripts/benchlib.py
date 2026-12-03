"""Shared parts of the outside-in benchmarks (scripts/bench-editors, T744 and
T887; scripts/bench-compare, T900).

* TreeSampler: memory and CPU of a launched process tree, sampled from the
  fork every INTERVAL seconds and again whenever a process of the tree starts
  or exits (T887). On macOS each process is read with proc_pid_rusage
  (resident size, phys_footprint -- what Activity Monitor calls Memory -- and
  CPU time) and kqueue reports every fork, exec and exit of a watched process.
  On Linux each process is read from /proc (resident size from statm, USS from
  smaps_rollup's private lines, CPU from stat) and the tree's child lists are
  re-read every 10 ms to see starts and exits. Elsewhere ps is used, on the
  timer only.
* On-screen windows of a process tree (macOS, CoreGraphics), for GUI apps.
* Terminal query answers and escape stripping for editors in a
  pseudo-terminal.
* Machine description and median (min-max) summaries.

Nothing here times anything by itself or decides pass or fail; the scripts
that import it say what is measured.
"""

from __future__ import annotations

import ctypes
import fcntl
import os
import platform
import pty
import struct
import termios
import re
import select
import statistics
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path

MIB = 1024 * 1024

# Terminal queries and the replies a typical xterm-compatible terminal sends.
QUERIES = [
    (re.compile(rb"\x1b\[0?c"), lambda m: b"\x1b[?62;22c"),
    (re.compile(rb"\x1b\[>0?c"), lambda m: b"\x1b[>1;10;0c"),
    (re.compile(rb"\x1b\[6n"), lambda m: b"\x1b[1;1R"),
    (re.compile(rb"\x1b\[5n"), lambda m: b"\x1b[0n"),
    (re.compile(rb"\x1b\[14t"), lambda m: b"\x1b[4;800;1200t"),
    (re.compile(rb"\x1b\[16t"), lambda m: b"\x1b[6;20;10t"),
    (re.compile(rb"\x1b\[18t"), lambda m: b"\x1b[8;40;120t"),
    (re.compile(rb"\x1bP\$q[^\x1b]*\x1b\\"), lambda m: b"\x1bP0$r\x1b\\"),
    (re.compile(rb"\x1b\]11;\?(?:\x07|\x1b\\)"),
     lambda m: b"\x1b]11;rgb:0000/0000/0000\x1b\\"),
    (re.compile(rb"\x1b\]10;\?(?:\x07|\x1b\\)"),
     lambda m: b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\"),
    (re.compile(rb"\x1b\[\?(\d+)\$p"),
     lambda m: b"\x1b[?" + m.group(1) + b";0$y"),
]
QUERY_ANY = re.compile(b"|".join(q.pattern for q, _ in QUERIES))
ESCAPES = re.compile(
    rb"\x1b\[[0-?]*[ -/]*[@-~]"          # CSI
    rb"|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)"  # OSC
    rb"|\x1b[P_^X][^\x1b]*\x1b\\"        # DCS / APC / PM / SOS
    rb"|\x1b[()*+][0-9A-Za-z]"           # charset designation
    rb"|\x1b[^\[\]P_^X()*+]"             # any other two-byte escape
)


class TerminalAnswerer:
    """Answers the terminal queries an editor writes to its pseudo-terminal,
    each once, as a typical terminal emulator would."""

    def __init__(self) -> None:
        self.pos = 0

    def feed(self, fd: int, raw: bytes | bytearray) -> None:
        """Answer every complete query in `raw` not answered yet."""
        last = self.pos
        for m in QUERY_ANY.finditer(raw, self.pos):
            for pattern, reply in QUERIES:
                pm = pattern.fullmatch(m.group(0))
                if pm:
                    os.write(fd, reply(pm))
                    break
            last = m.end()
        self.pos = max(last, len(raw) - 32)

    def reset(self) -> None:
        """Forget the position (the caller cleared its buffer)."""
        self.pos = 0


def spawn_in_pty(argv: list[str], env: dict[str, str], cwd: Path, rows: int,
                 cols: int) -> tuple[int, int]:
    """Start `argv` in a new pseudo-terminal of `rows` x `cols`; return
    (pid, terminal fd) once the child has replaced itself with `argv`.

    Waiting for the exec (a close-on-exec pipe reaches end of file) keeps the
    child's first moments, when it is still a copy of this Python process, out
    of every memory scan. An exec that fails exits the child with 127."""
    r, w = os.pipe()  # both ends close on exec
    pid, fd = pty.fork()
    if pid == 0:  # child: size the terminal, then become the program
        try:
            os.close(r)
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            os.chdir(cwd)
            os.execvpe(argv[0], argv, env)
        finally:
            os._exit(127)
    os.close(w)
    while True:
        try:
            if not os.read(r, 1):
                break
        except InterruptedError:
            continue
    os.close(r)
    return pid, fd


def screen_text(raw: bytes | bytearray) -> bytes:
    """The editor's output with escape sequences removed."""
    return ESCAPES.sub(b"", raw)


# ---------------------------------------------------------------------------
# Reading one process


@dataclass
class ProcInfo:
    """One reading of one process."""

    ppid: int | None
    rss: int  # resident bytes
    cpu: float  # user + system seconds
    footprint: int | None = None  # macOS phys_footprint, bytes
    uss: int | None = None  # Linux private (unique) bytes
    alive: bool = True


class _DarwinReader:
    """proc_pid_rusage and proc_listchildpids through libproc."""

    class _Rusage(ctypes.Structure):
        _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [
            (n, ctypes.c_uint64) for n in (
                "user", "system", "pkg_idle_wkups", "interrupt_wkups",
                "pageins", "wired", "resident", "footprint", "start", "exit",
                "child_user", "child_system", "child_pkg_idle_wkups",
                "child_interrupt_wkups", "child_pageins", "child_elapsed",
                "diskio_read", "diskio_written")]

    class _Timebase(ctypes.Structure):
        _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]

    def __init__(self) -> None:
        self.lib = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
        tb = self._Timebase()
        ctypes.CDLL("/usr/lib/libSystem.B.dylib").mach_timebase_info(ctypes.byref(tb))
        # CPU times are in Mach absolute time units.
        self.tick = tb.numer / tb.denom / 1e9
        self.buf = (ctypes.c_int * 4096)()

    def read(self, pid: int) -> ProcInfo | None:
        r = self._Rusage()
        if self.lib.proc_pid_rusage(pid, 2, ctypes.byref(r)) != 0:
            return None
        cpu = (r.user + r.system) * self.tick
        if r.exit:  # a zombie: its CPU counts, it holds no memory
            return ProcInfo(None, 0, cpu, 0, None, alive=False)
        return ProcInfo(None, r.resident, cpu, r.footprint)

    def children(self, pid: int) -> list[int]:
        n = self.lib.proc_listchildpids(pid, self.buf, ctypes.sizeof(self.buf))
        return [p for p in self.buf[:max(n, 0)] if p > 0]


class _LinuxReader:
    """/proc."""

    def __init__(self) -> None:
        self.tick = os.sysconf("SC_CLK_TCK")
        self.page = os.sysconf("SC_PAGE_SIZE")

    def read(self, pid: int) -> ProcInfo | None:
        d = Path("/proc") / str(pid)
        try:
            stat = (d / "stat").read_text()
            rss_pages = int((d / "statm").read_text().split()[1])
        except (OSError, ValueError, IndexError):
            return None
        fields = stat[stat.rindex(")") + 2:].split()
        cpu = (int(fields[11]) + int(fields[12])) / self.tick
        if fields[0] in ("Z", "X"):
            return ProcInfo(int(fields[1]), 0, cpu, None, 0, alive=False)
        uss = None
        try:
            uss = 0
            for line in (d / "smaps_rollup").read_text().splitlines():
                if line.startswith(("Private_Clean:", "Private_Dirty:",
                                    "Private_Hugetlb:")):
                    uss += int(line.split()[1]) * 1024
        except (OSError, ValueError, IndexError):
            uss = None
        return ProcInfo(int(fields[1]), rss_pages * self.page, cpu, None, uss)

    def children(self, pid: int) -> list[int]:
        kids: list[int] = []
        try:
            tasks = list((Path("/proc") / str(pid) / "task").iterdir())
        except OSError:
            return kids
        for t in tasks:
            try:
                kids += [int(x) for x in (t / "children").read_text().split()]
            except (OSError, ValueError):
                return self._children_by_scan(pid)
        return kids

    def _children_by_scan(self, pid: int) -> list[int]:
        """Without CONFIG_PROC_CHILDREN: every process's parent."""
        kids = []
        for d in Path("/proc").iterdir():
            if d.name.isdigit():
                try:
                    stat = (d / "stat").read_text()
                except OSError:
                    continue
                if int(stat[stat.rindex(")") + 2:].split()[1]) == pid:
                    kids.append(int(d.name))
        return kids


class _PsReader:
    """ps, for other systems: one ps call per scan."""

    def __init__(self) -> None:
        self.table: dict[int, tuple[int, int, float]] = {}

    def refresh(self) -> None:
        out = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,rss=,time="],
                             capture_output=True, text=True, check=False).stdout
        table = {}
        for line in out.splitlines():
            parts = line.split()
            if len(parts) != 4:
                continue
            secs = 0.0
            for p in parts[3].replace("-", ":").split(":"):
                secs = secs * 60 + float(p)
            table[int(parts[0])] = (int(parts[1]), int(parts[2]) * 1024, secs)
        self.table = table

    def read(self, pid: int) -> ProcInfo | None:
        p = self.table.get(pid)
        return None if p is None else ProcInfo(p[0], p[1], p[2])

    def children(self, pid: int) -> list[int]:
        return [c for c, (pp, _, _) in self.table.items() if pp == pid]


def _linux_alive(pid: int) -> bool:
    """Whether a process exists and is not a zombie."""
    try:
        stat = Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        return False
    return stat[stat.rindex(")") + 2:][:1] not in ("Z", "X")


def _reader():
    if sys.platform == "darwin":
        try:
            return _DarwinReader()
        except OSError:
            return _PsReader()
    if sys.platform.startswith("linux"):
        return _LinuxReader()
    return _PsReader()


# ---------------------------------------------------------------------------
# Sampling a tree


@dataclass
class Scan:
    """One scan of the whole tree: every live process read once."""

    t: float  # seconds since the fork
    reason: str  # "start", "timer", "fork", "exec", "exit", "final"
    processes: int  # live processes of the tree
    rss: int  # resident bytes, summed
    cpu: float  # CPU seconds of every process the launch started, summed
    footprint: int | None = None  # macOS
    uss: int | None = None  # Linux

    def as_dict(self) -> dict:
        """JSON form, memory in MiB."""
        d = {"t": round(self.t, 4), "reason": self.reason,
             "processes": self.processes, "rss_mib": round(self.rss / MIB, 2),
             "cpu_s": round(self.cpu, 4)}
        if self.footprint is not None:
            d["footprint_mib"] = round(self.footprint / MIB, 2)
        if self.uss is not None:
            d["uss_mib"] = round(self.uss / MIB, 2)
        return d


@dataclass
class TreeSampler:
    """Samples `root` and every process it starts (T887).

    A process once seen stays part of the tree while it lives, even if it is
    re-parented (a daemonized language server), and its last CPU reading still
    counts after it exits. Call service() whenever select() on fds() returns
    or wait_hint() runs out; it takes the timed scan when one is due and an
    extra scan for every start or exit seen since the last call."""

    root: int
    t0: float  # perf_counter() just before the fork
    interval: float = 0.25
    scans: list[Scan] = field(default_factory=list)

    def __post_init__(self) -> None:
        self.reader = _reader()
        self.known: set[int] = set()
        self.live: set[int] = set()
        self.cpu_last: dict[int, float] = {}
        self.kq = None
        if hasattr(select, "kqueue") and isinstance(self.reader, _DarwinReader):
            self.kq = select.kqueue()
        self.poll_children = isinstance(self.reader, _LinuxReader)
        self.next_timer = self.t0
        self.next_poll = self.t0
        self._watch(self.root)
        self.scan("start")
        self.next_timer = self.t0 + self.interval

    # -- process tree ------------------------------------------------------

    def _watch(self, pid: int) -> None:
        if pid in self.known:
            return
        self.known.add(pid)
        self.live.add(pid)
        if self.kq is not None:
            ev = select.kevent(
                pid, filter=select.KQ_FILTER_PROC, flags=select.KQ_EV_ADD,
                fflags=select.KQ_NOTE_FORK | select.KQ_NOTE_EXEC | select.KQ_NOTE_EXIT)
            try:
                self.kq.control([ev], 0, 0)
            except OSError:
                pass  # already gone

    def _discover(self) -> None:
        """Add every child of a live member, recursively."""
        stack = list(self.live)
        while stack:
            pid = stack.pop()
            for c in self.reader.children(pid):
                if c not in self.known:
                    self._watch(c)
                    stack.append(c)

    def pids(self) -> set[int]:
        """Processes of the tree believed alive."""
        return set(self.live)

    # -- scanning ----------------------------------------------------------

    def scan(self, reason: str) -> Scan:
        """Read every live process of the tree once."""
        if isinstance(self.reader, _PsReader):
            self.reader.refresh()
        self._discover()
        rss = 0
        foot = 0
        uss = 0
        have_foot = have_uss = False
        count = 0
        for pid in list(self.live):
            info = self.reader.read(pid)
            if info is None:
                self.live.discard(pid)
                continue
            self.cpu_last[pid] = max(self.cpu_last.get(pid, 0.0), info.cpu)
            if not info.alive:
                self.live.discard(pid)
                continue
            count += 1
            rss += info.rss
            if info.footprint is not None:
                foot += info.footprint
                have_foot = True
            if info.uss is not None:
                uss += info.uss
                have_uss = True
        s = Scan(time.perf_counter() - self.t0, reason, count, rss,
                 sum(self.cpu_last.values()),
                 foot if have_foot else None, uss if have_uss else None)
        self.scans.append(s)
        return s

    def fds(self) -> list[int]:
        """File descriptors to include in the caller's select()."""
        return [self.kq.fileno()] if self.kq is not None else []

    def wait_hint(self, now: float) -> float:
        """The longest the caller may block before calling service()."""
        due = self.next_timer
        if self.poll_children:
            due = min(due, self.next_poll)
        return max(0.0, due - now)

    def service(self, readable: list[int] | tuple = ()) -> list[Scan]:
        """Take the scans that are due; return them."""
        taken: list[Scan] = []
        if self.kq is not None and self.kq.fileno() in readable:
            reasons = []
            for ev in self.kq.control(None, 64, 0):
                if ev.fflags & select.KQ_NOTE_FORK:
                    reasons.append("fork")
                if ev.fflags & select.KQ_NOTE_EXEC:
                    reasons.append("exec")
                if ev.fflags & select.KQ_NOTE_EXIT:
                    reasons.append("exit")
            for reason in dict.fromkeys(reasons):
                taken.append(self.scan(reason))
        now = time.perf_counter()
        if self.poll_children and now >= self.next_poll:
            self.next_poll = now + 0.01
            before = set(self.live)
            gone = {p for p in before if not _linux_alive(p)}
            new = []
            for pid in before - gone:
                new += [c for c in self.reader.children(pid) if c not in self.known]
            if new:
                taken.append(self.scan("fork"))
            if gone:
                taken.append(self.scan("exit"))
        if now >= self.next_timer:
            taken.append(self.scan("timer"))
            self.next_timer = now + self.interval
        return taken

    def drain(self, seconds: float) -> None:
        """Keep sampling for `seconds` with nothing else to watch."""
        end = time.perf_counter() + seconds
        while True:
            now = time.perf_counter()
            if now >= end:
                break
            wait = min(end - now, self.wait_hint(now))
            fds = self.fds()
            if fds:
                r, _, _ = select.select(fds, [], [], wait)
            else:
                time.sleep(wait)
                r = []
            self.service(r)

    def close(self) -> None:
        """Release the kqueue."""
        if self.kq is not None:
            self.kq.close()
            self.kq = None

    # -- results -----------------------------------------------------------

    def peak(self) -> Scan | None:
        """The scan with the largest resident sum."""
        return max(self.scans, key=lambda s: s.rss, default=None)

    def summary(self) -> dict:
        """Peak and settled (last scan) memory, in MiB, and the most
        processes seen at once."""
        if not self.scans:
            return {}
        last = self.scans[-1]
        out = {
            "peak_rss_mib": max(s.rss for s in self.scans) / MIB,
            "settled_rss_mib": last.rss / MIB,
            "processes": max(s.processes for s in self.scans),
            "scans": len(self.scans),
        }
        if last.footprint is not None:
            out["peak_footprint_mib"] = max(s.footprint or 0 for s in self.scans) / MIB
            out["settled_footprint_mib"] = last.footprint / MIB
        if last.uss is not None:
            out["peak_uss_mib"] = max(s.uss or 0 for s in self.scans) / MIB
            out["settled_uss_mib"] = last.uss / MIB
        return out


def cpu_between(scans: list[Scan], start: float, end: float) -> float | None:
    """Percent of one core the tree used between two times since the fork,
    from the first scan at or after `start` to the last at or before `end`."""
    window = [s for s in scans if start <= s.t <= end]
    if len(window) < 2 or window[-1].t <= window[0].t:
        return None
    return 100.0 * (window[-1].cpu - window[0].cpu) / (window[-1].t - window[0].t)


def kill_tree(pids: set[int], sig: int) -> None:
    """Send `sig` to each of `pids` (processes this launch started)."""
    for p in pids:
        try:
            os.kill(p, sig)
        except (ProcessLookupError, PermissionError):
            pass


# ---------------------------------------------------------------------------
# Windows of GUI apps (macOS)

class _MacWindows:
    """On-screen windows through CoreGraphics (CGWindowListCopyWindowInfo)."""

    def __init__(self) -> None:
        cf = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
        cg = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
        vp = ctypes.c_void_p
        cg.CGWindowListCopyWindowInfo.restype = vp
        cg.CGWindowListCopyWindowInfo.argtypes = [ctypes.c_uint32, ctypes.c_uint32]
        cf.CFArrayGetCount.restype = ctypes.c_long
        cf.CFArrayGetCount.argtypes = [vp]
        cf.CFArrayGetValueAtIndex.restype = vp
        cf.CFArrayGetValueAtIndex.argtypes = [vp, ctypes.c_long]
        cf.CFDictionaryGetValue.restype = vp
        cf.CFDictionaryGetValue.argtypes = [vp, vp]
        cf.CFNumberGetValue.restype = ctypes.c_bool
        cf.CFNumberGetValue.argtypes = [vp, ctypes.c_int, vp]
        cf.CFStringGetCString.restype = ctypes.c_bool
        cf.CFStringGetCString.argtypes = [vp, ctypes.c_char_p, ctypes.c_long, ctypes.c_uint32]
        cf.CFRelease.argtypes = [vp]
        self.cf, self.cg = cf, cg
        self.keys = {k: vp.in_dll(cg, k).value for k in (
            "kCGWindowOwnerPID", "kCGWindowName", "kCGWindowLayer")}

    def _int(self, d, key) -> int | None:
        v = self.cf.CFDictionaryGetValue(d, self.keys[key])
        if not v:
            return None
        out = ctypes.c_int64()
        self.cf.CFNumberGetValue(v, 4, ctypes.byref(out))  # kCFNumberSInt64Type
        return out.value

    def _str(self, d, key) -> str | None:
        v = self.cf.CFDictionaryGetValue(d, self.keys[key])
        if not v:
            return None
        buf = ctypes.create_string_buffer(1024)
        if not self.cf.CFStringGetCString(v, buf, 1024, 0x08000100):  # UTF-8
            return None
        return buf.value.decode("utf-8", "replace")

    def windows(self, pids: set[int]) -> list[tuple[int, str | None]]:
        """(owner pid, title or None when unreadable) of every on-screen
        normal-layer window owned by one of `pids`."""
        arr = self.cg.CGWindowListCopyWindowInfo(1 | 16, 0)  # on screen, no desktop
        if not arr:
            return []
        out = []
        try:
            for i in range(self.cf.CFArrayGetCount(arr)):
                d = self.cf.CFArrayGetValueAtIndex(arr, i)
                pid = self._int(d, "kCGWindowOwnerPID")
                if pid in pids and (self._int(d, "kCGWindowLayer") or 0) == 0:
                    out.append((pid, self._str(d, "kCGWindowName")))
        finally:
            self.cf.CFRelease(arr)
        return out


def window_lister():
    """A lister of on-screen windows, or None where there is none (only
    macOS has one so far)."""
    if sys.platform == "darwin":
        try:
            return _MacWindows()
        except (OSError, ValueError):
            return None
    return None


# ---------------------------------------------------------------------------
# Reporting


def machine() -> dict[str, str]:
    """CPU, memory and OS of this machine, and its load now."""
    info = {"os": f"{platform.system()} {platform.release()}",
            "arch": platform.machine(),
            # Looking a program up stats every PATH entry, so its length can
            # show in startup times (T830).
            "PATH entries": str(len(os.environ.get("PATH", "").split(os.pathsep)))}
    if sys.platform == "darwin":
        def sysctl(key: str) -> str:
            return subprocess.run(["sysctl", "-n", key], capture_output=True,
                                  text=True, check=False).stdout.strip()
        info["cpu"] = f"{sysctl('machdep.cpu.brand_string')} ({sysctl('hw.ncpu')} cores)"
        info["ram"] = f"{int(sysctl('hw.memsize') or 0) // 2**30} GiB"
        info["os"] = "macOS " + subprocess.run(
            ["sw_vers", "-productVersion"], capture_output=True, text=True,
            check=False).stdout.strip() + f" (Darwin {platform.release()})"
    else:
        try:
            cpu = [ln for ln in Path("/proc/cpuinfo").read_text().splitlines()
                   if ln.startswith("model name")]
            info["cpu"] = f"{cpu[0].split(':', 1)[1].strip()} ({os.cpu_count()} cores)"
            mem = Path("/proc/meminfo").read_text().split()[1]
            info["ram"] = f"{int(mem) // 2**20} GiB"
        except (OSError, IndexError, ValueError):
            pass
    try:
        info["load"] = " ".join(f"{x:.1f}" for x in os.getloadavg())
    except OSError:
        pass
    return info


def summarize(values: list) -> dict:
    """Median, min and max of the values that are present."""
    vals = [v for v in values if v is not None]
    if not vals:
        return {"median": None, "min": None, "max": None, "n": 0}
    return {"median": statistics.median(vals), "min": min(vals),
            "max": max(vals), "n": len(vals)}


def fmt(s: dict, digits: int = 0, empty: str = "—") -> str:
    """'median (min–max)' for a summary."""
    if not s["n"]:
        return empty
    return (f"{s['median']:.{digits}f} "
            f"({s['min']:.{digits}f}–{s['max']:.{digits}f})")
