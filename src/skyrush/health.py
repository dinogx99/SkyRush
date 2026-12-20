"""How is this computer? Looked up directly, without a model and without
clicking through Settings: disks, memory, processor, battery, graphics card,
programs that crashed, sudden shutdowns, protection, updates, and what starts
with Windows. Reads only; takes about two seconds.

    facts = look()                  what was measured
    report(facts, "en")             lines for the user: a title, then one line
                                    per part with ✓ (good), ⚠ (to watch), ✗ (bad)
"""

from __future__ import annotations

import ctypes
import json
import re
import shutil
import subprocess
import sys
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone

DAYS = 7
GB = 1024**3


def _run(*argv: str, seconds: float = 4.0) -> str:
    """The output of one of Windows' own programs; fixed arguments only."""
    try:
        p = subprocess.run(
            argv,
            capture_output=True,
            timeout=seconds,
            stdin=subprocess.DEVNULL,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except (OSError, subprocess.SubprocessError):
        return ""
    return p.stdout.decode("utf-8", "replace") if p.returncode == 0 else ""


# --------------------------------------------------------------- measurements


def _memory() -> dict:
    class Status(ctypes.Structure):
        _fields_ = [("length", ctypes.c_ulong), ("load", ctypes.c_ulong)] + [
            (n, ctypes.c_ulonglong) for n in ("total", "free", "pt", "pf", "vt", "vf", "ve")
        ]

    s = Status(length=ctypes.sizeof(Status))
    if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(s)):
        return {}
    return {"total": s.total, "free": s.free, "percent": s.load}


def _disks() -> list[dict]:
    out = []
    mask = ctypes.windll.kernel32.GetLogicalDrives()
    for i in range(26):
        root = f"{chr(65 + i)}:\\"
        if mask >> i & 1 and ctypes.windll.kernel32.GetDriveTypeW(root) == 3:  # a disk of this computer
            try:
                u = shutil.disk_usage(root)
            except OSError:
                continue
            if u.total > 2 * GB:
                out.append({"name": root[:2], "total": u.total, "free": u.free})
    return out


def _times() -> tuple[int, int]:
    """(idle, all) processor time so far."""
    idle, kernel, user = (ctypes.c_ulonglong() for _ in range(3))
    ctypes.windll.kernel32.GetSystemTimes(*(ctypes.byref(v) for v in (idle, kernel, user)))
    return idle.value, kernel.value + user.value


def _programs() -> dict[int, tuple[str, int, int]]:
    """pid: (program, processor time, memory)."""
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.OpenProcess.restype = ctypes.c_void_p
    k.CloseHandle.argtypes = [ctypes.c_void_p]
    k.GetProcessTimes.argtypes = [ctypes.c_void_p] + [ctypes.c_void_p] * 4
    k.K32GetProcessMemoryInfo.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_ulong]
    k.QueryFullProcessImageNameW.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_wchar_p, ctypes.c_void_p]

    class Memory(ctypes.Structure):
        _fields_ = [("size", ctypes.c_ulong), ("faults", ctypes.c_ulong)] + [
            (f"v{i}", ctypes.c_size_t) for i in range(9)
        ]

    pids, got = (ctypes.c_ulong * 4096)(), ctypes.c_ulong()
    k.K32EnumProcesses(pids, ctypes.sizeof(pids), ctypes.byref(got))
    out = {}
    for pid in pids[: got.value // 4]:
        h = k.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        if not h:
            continue
        try:
            name, size = ctypes.create_unicode_buffer(1024), ctypes.c_ulong(1024)
            t = [ctypes.c_ulonglong() for _ in range(4)]
            m = Memory(size=ctypes.sizeof(Memory))
            if (
                k.QueryFullProcessImageNameW(h, 0, name, ctypes.byref(size))
                and k.GetProcessTimes(h, *(ctypes.byref(v) for v in t))
                and k.K32GetProcessMemoryInfo(h, ctypes.byref(m), ctypes.sizeof(m))
            ):
                out[pid] = (name.value.rsplit("\\", 1)[-1], t[2].value + t[3].value, m.v8)
        finally:
            k.CloseHandle(h)
    return out


def _load(seconds: float = 0.7) -> dict:
    """How busy the processor is, and which programs use it and the memory."""
    (idle0, all0), before = _times(), _programs()
    time.sleep(seconds)
    (idle1, all1), after = _times(), _programs()
    spent = max(1, all1 - all0)
    busy, memory = Counter(), Counter()
    for pid, (name, used, held) in after.items():
        memory[name] += held
        if pid in before and before[pid][0] == name:
            busy[name] += used - before[pid][1]
    return {
        "cpu": round(100 * (1 - (idle1 - idle0) / spent)),
        "busy": [(n, round(100 * v / spent)) for n, v in busy.most_common(3)],
        "memory_of": [(n, v) for n, v in memory.most_common(4)],
    }


def _events(log: str, where: str) -> list[dict]:
    query = f"*[System[{where} and TimeCreated[timediff(@SystemTime) <= {DAYS * 86_400_000}]]]"
    text = _run("wevtutil.exe", "qe", log, f"/q:{query}", "/f:xml", "/rd:true", "/c:200")
    out = []
    for e in re.findall(r"<Event .*?</Event>", text, re.S):
        source = re.search(r"Provider Name='([^']*)'", e)
        number = re.search(r"<EventID[^>]*>(\d+)<", e)
        when = re.search(r"SystemTime='([^']*)'", e)
        data = re.findall(r"<Data[^>]*>([^<]*)</Data>", e)
        out.append(
            {
                "source": source[1] if source else "",
                "id": int(number[1]) if number else 0,
                "at": when[1] if when else "",
                "what": data[0] if data else "",
            }
        )
    return out


def _crashes() -> dict:
    """Programs that crashed or froze, newest first: name, how often, when last."""
    count: Counter = Counter()
    last: dict[str, str] = {}
    for e in _events("Application", "(EventID=1000 or EventID=1002)"):
        if e["source"] in ("Application Error", "Application Hang") and e["what"]:
            count[e["what"]] += 1
            last.setdefault(e["what"], e["at"])
    return {"crashes": [(n, c, last[n]) for n, c in count.most_common(6)]}


def _sudden() -> dict:
    """Shutdowns nobody asked for, blue screens, and errors of a disk."""
    out = {"power_lost": 0, "blue_screens": 0, "disk_errors": 0}
    for e in _events("System", "(EventID=41 or EventID=1001 or EventID=7 or EventID=55 or EventID=153)"):
        source = e["source"].lower()
        if source == "microsoft-windows-kernel-power" and e["id"] == 41:
            out["power_lost"] += 1
        elif "systemerrorreporting" in source or source == "bugcheck":
            out["blue_screens"] += 1
        elif source in ("disk", "ntfs", "microsoft-windows-ntfs") and e["id"] in (7, 55, 153):
            out["disk_errors"] += 1
    return out


_PARTS = (
    "$ErrorActionPreference='SilentlyContinue';"
    "@{disks=@(Get-PhysicalDisk|%{@{name=$_.FriendlyName;health=[string]$_.HealthStatus}});"
    "full=(Get-CimInstance -Namespace root/wmi BatteryFullChargedCapacity|select -First 1).FullChargedCapacity;"
    "design=(Get-CimInstance -Namespace root/wmi BatteryStaticData|select -First 1).DesignedCapacity"
    "}|ConvertTo-Json -Depth 4 -Compress"
)


def _parts() -> dict:
    """What the disks say of themselves, and how much a full battery holds."""
    text = _run("powershell.exe", "-NoProfile", "-NonInteractive", "-Command", _PARTS, seconds=7)
    try:
        d = json.loads(text)
    except ValueError:
        return {}
    out = {"disk_health": [(x.get("name", ""), x.get("health", "")) for x in d.get("disks") or []]}
    if d.get("full") and d.get("design"):
        out["battery_holds"] = min(100, round(100 * d["full"] / d["design"]))
    return out


def _battery() -> dict:
    class Power(ctypes.Structure):
        _fields_ = [(n, ctypes.c_ubyte) for n in ("ac", "flag", "percent", "saver")] + [
            ("left", ctypes.c_ulong),
            ("full", ctypes.c_ulong),
        ]

    p = Power()
    if not ctypes.windll.kernel32.GetSystemPowerStatus(ctypes.byref(p)) or p.flag & 128 or p.percent > 100:
        return {}
    return {"battery": p.percent, "plugged": p.ac == 1}


def _graphics() -> dict:
    text = _run(
        "nvidia-smi.exe",
        "--query-gpu=name,temperature.gpu,memory.used,memory.total",
        "--format=csv,noheader,nounits",
    )
    m = re.match(r"\s*([^,]+),\s*(\d+)[\d.]*,\s*(\d+),\s*(\d+)", text)
    return {"gpu": {"name": m[1], "heat": int(m[2]), "used": int(m[3]), "total": int(m[4])}} if m else {}


def _registry() -> dict:
    import winreg as r

    def value(path, name, root=r.HKEY_LOCAL_MACHINE):
        try:
            with r.OpenKey(root, path, 0, r.KEY_READ | r.KEY_WOW64_64KEY) as k:
                return r.QueryValueEx(k, name)[0]
        except OSError:
            return None

    def exists(path):
        try:
            r.CloseKey(r.OpenKey(r.HKEY_LOCAL_MACHINE, path, 0, r.KEY_READ | r.KEY_WOW64_64KEY))
            return True
        except OSError:
            return False

    def names(root, path):
        try:
            with r.OpenKey(root, path, 0, r.KEY_READ | r.KEY_WOW64_64KEY) as k:
                return [r.EnumValue(k, i)[:2] for i in range(r.QueryInfoKey(k)[1])]
        except OSError:
            return []

    version = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"
    build = value(version, "CurrentBuildNumber") or "0"
    explorer = r"SOFTWARE\Microsoft\Windows\CurrentVersion"
    off = {
        n
        for root in (r.HKEY_CURRENT_USER, r.HKEY_LOCAL_MACHINE)
        for n, v in names(root, rf"{explorer}\Explorer\StartupApproved\Run")
        if isinstance(v, bytes) and v[:1] and v[0] & 1
    }
    starts = {
        n for root in (r.HKEY_CURRENT_USER, r.HKEY_LOCAL_MACHINE) for n, _ in names(root, rf"{explorer}\Run") if n
    }
    defender = r"SOFTWARE\Microsoft\Windows Defender"
    stamp, age = value(rf"{defender}\Signature Updates", "SignaturesLastUpdated"), None
    if isinstance(stamp, bytes) and len(stamp) == 8:
        age = (time.time() - (int.from_bytes(stamp, "little") / 1e7 - 11_644_473_600)) / 86_400
    return {
        "windows": f"Windows {11 if int(build) >= 22000 else 10}",
        "cpu_name": (value(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString") or "").strip(),
        "starts_with_windows": len(starts - off),
        "restart_waits": exists(rf"{explorer}\WindowsUpdate\Auto Update\RebootRequired"),
        "protection_off": value(rf"{defender}\Real-Time Protection", "DisableRealtimeMonitoring") == 1,
        "protection_age": age if age is None or age >= 0 else 0,
    }


def look() -> dict | None:
    """Everything at once, each part on a thread of its own. None: this is not
    Windows. A part that cannot be read is left out."""
    if sys.platform != "win32":
        return None

    def part(f):
        try:
            return f()
        except Exception:  # one part that cannot be read never hides the others
            return {}

    facts: dict = {"memory": part(_memory), "disks": part(_disks) or []}
    facts["up_days"] = ctypes.c_ulonglong(_uptime()).value / 86_400_000
    with ThreadPoolExecutor(8) as pool:
        for found in pool.map(part, (_load, _crashes, _sudden, _parts, _battery, _graphics, _registry)):
            facts.update(found)
    return facts


def _uptime() -> int:
    f = ctypes.windll.kernel32.GetTickCount64
    f.restype = ctypes.c_ulonglong
    return f()


# ------------------------------------------------------------------ in words

_AR = re.compile("[\u0600-\u06ff]")


def _size(n: float) -> str:
    return f"{n / GB:.0f} GB" if n >= 10 * GB else f"{n / GB:.1f} GB"


def _ago(at: str, ar: bool) -> str:
    try:
        then = datetime.fromisoformat(re.sub(r"\.\d+Z?$", "", at).rstrip("Z")).replace(tzinfo=timezone.utc)
    except ValueError:
        return ""
    days = (datetime.now(timezone.utc) - then).total_seconds() / 86_400
    if days < 1:
        return "آخرها اليوم" if ar else "last one today"
    n = round(days)
    return f"آخرها قبل {n} يوم" if ar else f"last one {n} day{'s' if n > 1 else ''} ago"


def _program(name: str) -> str:
    return re.sub(r"\.exe$", "", name, flags=re.I)


def findings(facts: dict, ar: bool = False) -> list[tuple[str, str]]:
    """("good" | "watch" | "bad", what) for every part that was read."""
    out: list[tuple[str, str]] = []

    def add(sort, arabic, english):
        out.append((sort, arabic if ar else english))

    for d in facts.get("disks") or []:
        share = 100 * d["free"] / max(1, d["total"])
        sort = "bad" if share < 5 or d["free"] < 5 * GB else "watch" if share < 12 else "good"
        tip = {
            "bad": (" – احذف ما لا تحتاجه", " – free some space soon"),
            "watch": (" – يقترب من الامتلاء", " – getting full"),
        }
        a, e = tip.get(sort, ("", ""))
        add(
            sort,
            f"القرص {d['name']} فيه {_size(d['free'])} فارغة من {_size(d['total'])}{a}",
            f"Disk {d['name']} has {_size(d['free'])} free of {_size(d['total'])}{e}",
        )
    for name, health in facts.get("disk_health") or []:
        if health and health.lower() not in ("healthy", "0", "unknown"):
            add(
                "bad",
                f"القرص {name} يبلغ عن عطل: انسخ ملفاتك الآن",
                f"The disk {name} reports a fault: back up your files now",
            )
    if facts.get("disk_errors"):
        n = facts["disk_errors"]
        add("watch", f"سجّل ويندوز {n} أخطاء في القرص هذا الأسبوع", f"Windows logged {n} disk errors this week")
    if m := facts.get("memory"):
        sort = "bad" if m["percent"] >= 92 else "watch" if m["percent"] >= 82 else "good"
        top = ", ".join(f"{_program(n)} {_size(v)}" for n, v in (facts.get("memory_of") or [])[:3])
        add(
            sort,
            f"الذاكرة مستعملة {m['percent']}% من {_size(m['total'])}" + (f" – الأكثر: {top}" if top else ""),
            f"Memory is {m['percent']}% used of {_size(m['total'])}" + (f" – most: {top}" if top else ""),
        )
    if (cpu := facts.get("cpu")) is not None:
        sort = "bad" if cpu >= 92 else "watch" if cpu >= 75 else "good"
        top = ", ".join(f"{_program(n)} {v}%" for n, v in facts.get("busy") or [] if v >= 5)
        add(
            sort,
            f"المعالج يعمل بنسبة {cpu}%" + (f" – الأكثر: {top}" if top else ""),
            f"The processor is {cpu}% busy" + (f" – most: {top}" if top else ""),
        )
    if g := facts.get("gpu"):
        sort = "bad" if g["heat"] >= 88 else "watch" if g["heat"] >= 80 else "good"
        add(sort, f"بطاقة الرسومات حرارتها {g['heat']}°", f"The graphics card is at {g['heat']} °C")
    if (b := facts.get("battery")) is not None:
        holds = facts.get("battery_holds")
        sort = "good" if holds is None or holds >= 75 else "watch" if holds >= 50 else "bad"
        add(
            sort,
            f"البطارية {b}%" + (f"، وما زالت تحمل {holds}% من سعتها الأصلية" if holds else ""),
            f"Battery at {b}%" + (f"; it still holds {holds}% of what it did when new" if holds else ""),
        )
    if "crashes" in facts:
        if facts["crashes"]:
            many = sum(c for _, c, _ in facts["crashes"])
            names = ", ".join(f"{_program(n)} ×{c}" for n, c, _ in facts["crashes"][:3])
            ago = _ago(max(at for _, _, at in facts["crashes"]), ar)
            add(
                "bad" if many >= 10 else "watch",
                f"برامج أُغلقت فجأة خلال {DAYS} أيام: {names}" + (f" ({ago})" if ago else ""),
                f"Programs that closed suddenly in {DAYS} days: {names}" + (f" ({ago})" if ago else ""),
            )
        else:
            add("good", f"لم يتعطل أي برنامج خلال {DAYS} أيام", f"No program crashed in {DAYS} days")
    if facts.get("blue_screens"):
        n = facts["blue_screens"]
        add("bad", f"الشاشة الزرقاء ظهرت {n} مرة هذا الأسبوع", f"Blue screens this week: {n}")
    elif facts.get("power_lost"):
        n = facts["power_lost"]
        add(
            "watch",
            f"انطفأ الجهاز فجأة {n} مرة هذا الأسبوع",
            f"The computer went off suddenly {n} time{'s' if n > 1 else ''} this week",
        )
    age = facts.get("protection_age")
    if facts.get("protection_off"):
        add("watch", "حماية ويندوز الفورية متوقفة", "The real-time protection of Windows is off")
    elif age is not None:
        if age > 7:
            add(
                "watch",
                f"حماية ويندوز لم تُحدّث منذ {age:.0f} أيام",
                f"Windows protection was not updated for {age:.0f} days",
            )
        else:
            add("good", "حماية ويندوز تعمل ومحدّثة", "Windows protection is on and up to date")
    if facts.get("restart_waits"):
        add("watch", "تحديث ويندوز ينتظر إعادة التشغيل", "A Windows update waits for a restart")
    elif (up := facts.get("up_days") or 0) > 10:
        add("watch", f"الجهاز يعمل منذ {up:.0f} يومًا: أعد تشغيله", f"It has been on for {up:.0f} days: restart it")
    if (n := facts.get("starts_with_windows") or 0) > 12:
        add("watch", f"{n} برنامجًا يبدأ مع ويندوز ويبطئ الإقلاع", f"{n} programs start with Windows and slow it down")
    return out


MARK = {"good": "✓", "watch": "⚠", "bad": "✗"}


def report(facts: dict, language: str = "en") -> str:
    """The summary the user reads: the verdict first, what is wrong before
    what is fine."""
    ar = language == "ar"
    found = findings(facts, ar)
    bad, watch = (sum(s == k for s, _ in found) for k in ("bad", "watch"))
    if bad:
        title = "جهازك يحتاج عناية" if ar else "Your computer needs attention"
    elif watch:
        title = "جهازك جيد، مع أشياء تستحق الانتباه" if ar else "Your computer is fine, with a few things to watch"
    else:
        title = "جهازك بحالة ممتازة" if ar else "Your computer is in great shape"
    order = {"bad": 0, "watch": 1, "good": 2}
    lines = [f"{MARK[s]} {text}" for s, text in sorted(found, key=lambda f: order[f[0]])]
    return "\n".join([f"# {title}", *lines[:11]])


# ------------------------------------------------------- was that the question?

_MACHINE = r"(?:computer|pc|laptop|notebook|machine|system|device)"
_ASKS = re.compile(
    rf"\b(?:how(?:'s| is| are| does)|check|is|diagnos\w*|scan|test|inspect|analy[sz]e|what(?:'s| is)(?: wrong| the matter)? with|"
    rf"why is|tell me about)\b.{{0,40}}\b(?:my|the|this)\s+{_MACHINE}\b(?!\s+(?:settings|name|on|off)\b)"
    rf"(?!.{{0,30}}\b(?:connected|locked|updated to|in the|for sale)\b)|"
    rf"\b{_MACHINE}\s+(?:health|status|check(?:up)?|diagnos\w*)\b|\bhealth\s+(?:check|of\s+(?:my|the|this)\s+{_MACHINE})\b|"
    r"\b(?:did|has|have|which|what|any)\b.{0,30}\b(?:app|program|application)s?\b.{0,20}\b(?:crash\w*|close[ds]? (?:suddenly|by (?:itself|themselves)))\b",
    re.I,
)
_ASKS_AR = re.compile(
    r"(?:كيف|حالة|صحة|افحص|إفحص|فحص|شخّص|شخص|هل|ما بال|ماذا حدث|لماذا|حلل|تحقق من|سليم|بطيء).{0,30}"
    r"(?:جهازي|الجهاز|حاسوبي|الحاسوب|كمبيوتري|الكمبيوتر|الكومبيوتر|كومبيوتري|لابتوبي|اللابتوب|النظام)|"
    r"(?:برامج|برنامج|تطبيق|تطبيقات).{0,25}(?:توقف|تعطل|أغلق|اغلق|انغلق|انهار)"
)
_ORDERS = re.compile(r"\b(?:turn|shut|switch|lock|restart|reboot|sleep|rename|connect|buy|sell|find|search)\b", re.I)


def asked(text: str) -> str | None:
    """The language of a question about the computer's health, else None."""
    s = " ".join((text or "").split())
    if len(s) > 160:
        return None
    if _AR.search(s):
        return "ar" if _ASKS_AR.search(s) and not re.search(r"أطفئ|اطفئ|أغلق الجهاز|أعد تشغيل|اشتر", s) else None
    return "en" if _ASKS.search(s) and not _ORDERS.search(s) else None
