#!/usr/bin/env python3
"""Measures start, memory and idle CPU of the program on Windows.

Usage: python scripts/windows_bench.py <name>=<program.exe> [...] [--runs 5]
           [--json results.json]

Every run gets a Windows desktop of its own, an empty profile folder and a
GitHub that is a small server in this script. So the program never shows on
the screen of the person, takes no keys from them, and does not see their
profile (GOSH_BACKUP_PROFILE_DIR).

Two situations are measured: the first start with nothing in the profile,
and a start that signs in with a saved token and loads 101 repositories.
The first run of each program is a warm-up and is not counted.
"""

import argparse
import ctypes
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from ctypes import wintypes
from http.server import ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tests"))
from github_fixture import GitHubFixture  # noqa: E402

TOKEN = "fixture-session"
PROFILE = "gosh-github-backup-manager.json"
GENERIC_ALL = 0x10000000
WM_CLOSE = 0x0010
CREATE_UNICODE_ENVIRONMENT = 0x400
# When memory is read, in seconds after the window came.
SAMPLES = (3, 10, 25)

kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
user32 = ctypes.WinDLL("user32", use_last_error=True)
psapi = ctypes.WinDLL("psapi", use_last_error=True)


class StartupInfo(ctypes.Structure):
    _fields_ = [
        ("cb", wintypes.DWORD),
        ("lpReserved", wintypes.LPWSTR),
        ("lpDesktop", wintypes.LPWSTR),
        ("lpTitle", wintypes.LPWSTR),
        *[(name, wintypes.DWORD) for name in "x y w h cx cy fill flags".split()],
        ("wShowWindow", wintypes.WORD),
        ("cbReserved2", wintypes.WORD),
        ("lpReserved2", ctypes.c_void_p),
        ("hStdInput", wintypes.HANDLE),
        ("hStdOutput", wintypes.HANDLE),
        ("hStdError", wintypes.HANDLE),
    ]


class ProcessInformation(ctypes.Structure):
    _fields_ = [
        ("hProcess", wintypes.HANDLE),
        ("hThread", wintypes.HANDLE),
        ("dwProcessId", wintypes.DWORD),
        ("dwThreadId", wintypes.DWORD),
    ]


class Memory(ctypes.Structure):
    _fields_ = [
        ("cb", wintypes.DWORD),
        ("PageFaultCount", wintypes.DWORD),
        *[
            (name, ctypes.c_size_t)
            for name in (
                "PeakWorkingSetSize WorkingSetSize QuotaPeakPagedPoolUsage QuotaPagedPoolUsage "
                "QuotaPeakNonPagedPoolUsage QuotaNonPagedPoolUsage PagefileUsage "
                "PeakPagefileUsage PrivateUsage"
            ).split()
        ],
    ]


WindowCallback = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
user32.CreateDesktopW.restype = wintypes.HANDLE
user32.CreateDesktopW.argtypes = [
    wintypes.LPCWSTR,
    ctypes.c_void_p,
    ctypes.c_void_p,
    wintypes.DWORD,
    wintypes.DWORD,
    ctypes.c_void_p,
]
user32.EnumDesktopWindows.argtypes = [wintypes.HANDLE, WindowCallback, wintypes.LPARAM]
user32.SetThreadDesktop.argtypes = [wintypes.HANDLE]
user32.CloseDesktop.argtypes = [wintypes.HANDLE]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Memory), wintypes.DWORD]
kernel32.CreateProcessW.argtypes = [
    wintypes.LPCWSTR,
    wintypes.LPWSTR,
    ctypes.c_void_p,
    ctypes.c_void_p,
    wintypes.BOOL,
    wintypes.DWORD,
    ctypes.c_void_p,
    wintypes.LPCWSTR,
    ctypes.POINTER(StartupInfo),
    ctypes.POINTER(ProcessInformation),
]
kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
kernel32.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
kernel32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4


def check(result: int) -> int:
    if not result:
        raise ctypes.WinError(ctypes.get_last_error())
    return result


def windows_of(desktop: int, process: int) -> list[int]:
    found: list[int] = []

    def look(window: int, _: int) -> bool:
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
        if owner.value == process and user32.IsWindowVisible(window):
            found.append(window)
        return True

    user32.EnumDesktopWindows(desktop, WindowCallback(look), 0)
    return found


def memory_of(process: int) -> dict:
    data = Memory(cb=ctypes.sizeof(Memory))
    check(psapi.GetProcessMemoryInfo(process, ctypes.byref(data), data.cb))
    mib = 1024 * 1024
    return {
        "working_set": data.WorkingSetSize / mib,
        "private": data.PrivateUsage / mib,
        "peak": data.PeakWorkingSetSize / mib,
    }


def cpu_of(process: int) -> float:
    times = [wintypes.FILETIME() for _ in range(4)]
    check(kernel32.GetProcessTimes(process, *map(ctypes.byref, times)))
    return sum(((t.dwHighDateTime << 32) + t.dwLowDateTime) / 1e7 for t in times[2:])


def one_run(program: Path, signed_in: bool, port: int) -> dict:
    """Runs in a thread of its own, which moves to the new desktop."""
    home = Path(tempfile.mkdtemp(prefix="gosh-bench-"))
    if signed_in:
        text = json.dumps({"token": TOKEN, "settings": {}, "backup_history": []})
        (home / PROFILE).write_text(text, encoding="utf-8")
    environment = {
        **os.environ,
        "RUST_LOG": "off",
        "GOSH_BACKUP_PROFILE_DIR": str(home),
        "GOSH_GITHUB_API_ROOT": f"http://127.0.0.1:{port}",
        "GOSH_GITHUB_DEVICE_ROOT": f"http://127.0.0.1:{port}",
    }
    block = "".join(f"{key}={value}\0" for key, value in sorted(environment.items())) + "\0"
    name = f"gosh-bench-{os.getpid()}-{time.monotonic_ns()}"
    desktop = check(user32.CreateDesktopW(name, None, None, 0, GENERIC_ALL, None))
    check(user32.SetThreadDesktop(desktop))
    startup = StartupInfo(cb=ctypes.sizeof(StartupInfo), lpDesktop=name)
    information = ProcessInformation()
    begin = time.perf_counter()
    check(
        kernel32.CreateProcessW(
            str(program),
            None,
            None,
            None,
            False,
            CREATE_UNICODE_ENVIRONMENT,
            ctypes.create_unicode_buffer(block),
            str(home),
            ctypes.byref(startup),
            ctypes.byref(information),
        )
    )
    process = information.hProcess
    try:
        while not (found := windows_of(desktop, information.dwProcessId)):
            if kernel32.WaitForSingleObject(process, 0) == 0:
                raise RuntimeError(f"{program.name} ended before its window came")
            if time.perf_counter() - begin > 60:
                raise RuntimeError(f"{program.name} shows no window")
            time.sleep(0.002)
        shown = time.perf_counter()
        result = {"window_ms": (shown - begin) * 1000}
        cpu = {}
        for second in SAMPLES:
            time.sleep(max(0.0, shown + second - time.perf_counter()))
            result[f"at_{second}s"] = memory_of(process)
            cpu[second] = (cpu_of(process), time.perf_counter())
        (first, start), (last, end) = cpu[SAMPLES[-2]], cpu[SAMPLES[-1]]
        result["cpu_seconds_to_start"] = cpu[SAMPLES[0]][0]
        result["idle_cpu_percent_of_a_core"] = 100 * (last - first) / (end - start)
        closing = time.perf_counter()
        for window in found:
            user32.PostMessageW(window, WM_CLOSE, 0, 0)
        ended = kernel32.WaitForSingleObject(process, 10_000) == 0
        result["close_ms"] = (time.perf_counter() - closing) * 1000 if ended else None
        return result
    finally:
        # Only the program that this run has started.
        kernel32.TerminateProcess(process, 1)
        kernel32.CloseHandle(process)
        kernel32.CloseHandle(information.hThread)
        shutil.rmtree(home, ignore_errors=True)


def in_thread(*arguments) -> dict:
    box: dict = {}

    def work() -> None:
        try:
            box["result"] = one_run(*arguments)
        except Exception as error:  # noqa: BLE001 - handed to the caller
            box["error"] = error

    thread = threading.Thread(target=work)
    thread.start()
    thread.join()
    if "error" in box:
        raise box["error"]
    return box["result"]


def middle(runs: list[dict], *path: str) -> float:
    values = []
    for run in runs:
        for key in path:
            run = run[key]
        values.append(run)
    return statistics.median(values)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("programs", nargs="+", metavar="name=program.exe")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--json", type=Path)
    options = parser.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", 0), GitHubFixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()

    everything = {}
    late = f"at_{SAMPLES[-1]}s"
    print("| Program | Start | Window | CPU to start | Private | Working set | Peak | Idle CPU |")
    print("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |")
    for entry in options.programs:
        name, _, path = entry.partition("=")
        program = Path(path).resolve(strict=True)
        for situation, signed_in in (("empty profile", False), ("101 repositories", True)):
            arguments = (program, signed_in, server.server_port)
            in_thread(*arguments)
            runs = [in_thread(*arguments) for _ in range(options.runs)]
            everything[f"{name}, {situation}"] = runs
            print(
                f"| {name} | {situation} | {middle(runs, 'window_ms'):.0f} ms "
                f"| {middle(runs, 'cpu_seconds_to_start'):.2f} s "
                f"| {middle(runs, late, 'private'):.0f} MiB "
                f"| {middle(runs, late, 'working_set'):.0f} MiB "
                f"| {middle(runs, late, 'peak'):.0f} MiB "
                f"| {middle(runs, 'idle_cpu_percent_of_a_core'):.1f} % |",
                flush=True,
            )
        print(f"  {name}: {program.stat().st_size:,} bytes", file=sys.stderr)
    version = subprocess.run(["cmd", "/c", "ver"], capture_output=True, text=True).stdout.strip()
    print(f"\nMedian of {options.runs} runs, {os.cpu_count()} logical cores, {version}.")
    if options.json:
        options.json.write_text(json.dumps(everything, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
