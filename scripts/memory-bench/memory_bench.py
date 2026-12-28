#!/usr/bin/env python3
"""Memory benchmark for a desktop binary (Linux, /proc only, stdlib only).

Launches a target binary with an isolated HOME, samples
/proc/<pid>/status (VmRSS, VmHWM, Threads) and /proc/<pid>/smaps_rollup
(Rss, Pss, Private_*, Shared_*, Anonymous, Swap) plus utime/stime from
/proc/<pid>/stat at configurable times after launch, repeats for N runs,
and emits machine-readable JSON plus a human Markdown summary.

Budgets: ``--budget-mib rss=220`` fails (exit 1) when the observed value
exceeds the budget by more than ``--budget-tolerance-pct`` percent.
Compare: ``--compare before.json after.json`` prints a Before/After/Change
table from two earlier JSON results.

Only PIDs/process groups this tool started are signalled (the target is
launched in its own session; cleanup is SIGTERM to that group, then
SIGKILL after a grace period). No root required: only /proc/<own child>.
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import platform
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

TOOL_NAME = "memory_bench.py"
TOOL_VERSION = "1.0.0"
SCHEMA_VERSION = 1
KIB_PER_MIB = 1024.0

# Canonical metrics used in summary tables, budgets and compare.
# "private" is derived (Private_Clean + Private_Dirty from smaps_rollup);
# all others map directly onto a sampled field ending in "_kib".
METRICS = ["rss", "pss", "private", "vmhwm", "anonymous", "swap"]
METRIC_LABELS = {
    "rss": "RSS",
    "pss": "PSS",
    "private": "Private (clean+dirty)",
    "vmhwm": "VmHWM peak RSS",
    "anonymous": "Anonymous",
    "swap": "Swap",
}
EXIT_OK = 0
EXIT_BUDGET_FAIL = 1
EXIT_ERROR = 2


def kib_to_mib(kib: float | None) -> float | None:
    return None if kib is None else round(kib / KIB_PER_MIB, 3)


def parse_kv_kib(text: str) -> dict[str, int]:
    """Parse 'Key:  123 kB' lines (status / smaps_rollup) into KiB ints."""
    out: dict[str, int] = {}
    for line in text.splitlines():
        key, sep, rest = line.partition(":")
        if not sep:
            continue
        parts = rest.split()
        if len(parts) >= 1 and parts[0].isdigit():
            out[key.strip()] = int(parts[0])
    return out


def read_status(pid: int) -> dict[str, int]:
    with open(f"/proc/{pid}/status", encoding="utf-8") as fh:
        return parse_kv_kib(fh.read())


def read_smaps_rollup(pid: int) -> dict[str, int]:
    with open(f"/proc/{pid}/smaps_rollup", encoding="utf-8") as fh:
        return parse_kv_kib(fh.read())


def read_cpu_seconds(pid: int, clk_tck: int) -> tuple[float, float]:
    """Return (utime_s, stime_s) from /proc/<pid>/stat fields 14 and 15."""
    with open(f"/proc/{pid}/stat", encoding="utf-8") as fh:
        text = fh.read()
    # comm (field 2) is parenthesised and may contain spaces/parens;
    # everything after the final ')' starts at field 3.
    after = text.rsplit(")", 1)[1].split()
    utime_ticks = int(after[14 - 3])
    stime_ticks = int(after[15 - 3])
    return utime_ticks / clk_tck, stime_ticks / clk_tck


def sample_once(pid: int, t_s: float, clk_tck: int,
                prev_cpu: tuple[float, float, float] | None) -> dict:
    """Sample one process. prev_cpu = (monotonic_t, utime_s, stime_s)."""
    sample: dict = {"t_s": round(t_s, 3), "alive": True}
    now = time.monotonic()
    try:
        status = read_status(pid)
    except (FileNotFoundError, ProcessLookupError):
        sample["alive"] = False
        return sample
    sample["vmrss_kib"] = status.get("VmRSS")
    sample["vmhwm_kib"] = status.get("VmHWM")
    sample["vmpeak_kib"] = status.get("VmPeak")
    sample["threads"] = status.get("Threads")
    try:
        smaps = read_smaps_rollup(pid)
    except (FileNotFoundError, ProcessLookupError, PermissionError) as exc:
        smaps = {}
        sample["smaps_error"] = f"{type(exc).__name__}: {exc}"
    sample["rss_kib"] = smaps.get("Rss", sample["vmrss_kib"])
    sample["pss_kib"] = smaps.get("Pss")
    sample["pss_dirty_kib"] = smaps.get("Pss_Dirty")
    sample["private_clean_kib"] = smaps.get("Private_Clean")
    sample["private_dirty_kib"] = smaps.get("Private_Dirty")
    sample["shared_clean_kib"] = smaps.get("Shared_Clean")
    sample["shared_dirty_kib"] = smaps.get("Shared_Dirty")
    sample["anonymous_kib"] = smaps.get("Anonymous")
    sample["swap_kib"] = smaps.get("Swap")
    pc, pd = sample["private_clean_kib"], sample["private_dirty_kib"]
    sample["private_kib"] = (pc + pd) if (pc is not None and pd is not None) else None
    try:
        utime_s, stime_s = read_cpu_seconds(pid, clk_tck)
    except (FileNotFoundError, ProcessLookupError, ValueError, IndexError):
        utime_s = stime_s = None
    if utime_s is not None:
        sample["cpu_utime_s"] = round(utime_s, 3)
        sample["cpu_stime_s"] = round(stime_s, 3)
        total = utime_s + stime_s
        sample["_cpu_now"] = (now, utime_s, stime_s)
        if prev_cpu is not None and now > prev_cpu[0]:
            used = total - (prev_cpu[1] + prev_cpu[2])
            sample["cpu_interval_pct"] = round(100.0 * used / (now - prev_cpu[0]), 2)
        if t_s > 0:
            sample["cpu_cumulative_pct"] = round(100.0 * total / t_s, 2)
    return sample


def metric_kib(sample: dict, metric: str) -> float | None:
    key = {
        "rss": "rss_kib", "pss": "pss_kib", "private": "private_kib",
        "vmhwm": "vmhwm_kib", "anonymous": "anonymous_kib", "swap": "swap_kib",
    }[metric]
    value = sample.get(key)
    return float(value) if value is not None else None


def sha256_file(path: str) -> str | None:
    try:
        digest = hashlib.sha256()
        with open(path, "rb") as fh:
            for chunk in iter(lambda: fh.read(1024 * 1024), b""):
                digest.update(chunk)
        return digest.hexdigest()
    except OSError:
        return None


def git_rev_and_dirty(cwd: str) -> tuple[str | None, bool | None]:
    try:
        rev = subprocess.run(
            ["git", "rev-parse", "HEAD"], cwd=cwd, capture_output=True,
            text=True, timeout=10, check=False,
        )
        if rev.returncode != 0:
            return None, None
        dirty = subprocess.run(
            ["git", "status", "--porcelain"], cwd=cwd, capture_output=True,
            text=True, timeout=10, check=False,
        )
        return rev.stdout.strip() or None, bool(dirty.stdout.strip())
    except (OSError, subprocess.SubprocessError):
        return None, None


def build_env_block(binary: str, args: dict) -> dict:
    rev, dirty = git_rev_and_dirty(os.getcwd())
    size = None
    try:
        size = os.path.getsize(binary)
    except OSError:
        pass
    return {
        "timestamp_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "hostname": platform.node(),
        "os": platform.system(),
        "os_release": platform.release(),
        "os_version": platform.version(),
        "machine": platform.machine(),
        "cpu_count": os.cpu_count(),
        "python_version": platform.python_version(),
        "git_rev": rev,
        "git_dirty": dirty,
        "binary": {
            "path": os.path.abspath(binary),
            "size_bytes": size,
            "sha256": None if args["skip_hash"] else sha256_file(binary),
        },
        "display": {
            "DISPLAY": os.environ.get("DISPLAY"),
            "WAYLAND_DISPLAY": os.environ.get("WAYLAND_DISPLAY"),
            "XDG_SESSION_TYPE": os.environ.get("XDG_SESSION_TYPE"),
        },
        "label": args["label"],
        "profile_mode": args["profile_mode"],
        "runs_requested": args["runs"],
        "samples_s": args["samples"],
        "target_args": args["target_args"],
        "clk_tck": args["clk_tck"],
    }


def terminate_group(proc: subprocess.Popen, grace_s: float) -> str:
    """SIGTERM then SIGKILL the child's own process group only."""
    if proc.poll() is not None:
        return "already_exited"
    try:
        pgid = os.getpgid(proc.pid)
    except OSError:
        pgid = proc.pid
    if pgid != proc.pid:  # start_new_session guarantees this; refuse otherwise
        proc.terminate()
        try:
            proc.wait(timeout=grace_s)
            return "SIGTERM"
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=5)
            return "SIGKILL"
    try:
        os.killpg(pgid, signal.SIGTERM)
    except (ProcessLookupError, PermissionError):
        pass
    try:
        proc.wait(timeout=grace_s)
        return "SIGTERM"
    except subprocess.TimeoutExpired:
        pass
    try:
        os.killpg(pgid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass
    proc.wait(timeout=5)
    return "SIGKILL"


def run_one(binary: str, target_args: list[str], run_index: int,
            sample_times: list[float], home: str, extra_env: dict[str, str],
            grace_s: float, clk_tck: int) -> dict:
    env = dict(os.environ)  # passthrough incl. DISPLAY/WAYLAND_DISPLAY/PATH
    env["HOME"] = home
    env.update(extra_env)
    record: dict = {"run": run_index, "home": home, "samples": []}
    t0 = time.monotonic()
    proc: subprocess.Popen | None = None
    try:
        proc = subprocess.Popen(
            [binary, *target_args], env=env, stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            start_new_session=True, cwd=os.getcwd(),
        )
        record["pid"] = proc.pid
        prev_cpu = None
        idx = 0
        while idx < len(sample_times):
            if proc.poll() is not None:
                break
            elapsed = time.monotonic() - t0
            wait = sample_times[idx] - elapsed
            if wait > 0:
                time.sleep(min(wait, 0.05))
                continue
            sample = sample_once(proc.pid, elapsed, clk_tck, prev_cpu)
            if "_cpu_now" in sample:
                prev_cpu = sample.pop("_cpu_now")
            if sample.get("alive"):
                record["samples"].append(sample)
            else:
                break
            idx += 1
        # Hold the process until the last scheduled sample, then stop it.
        while True:
            done = proc.poll() is not None
            elapsed = time.monotonic() - t0
            if done or elapsed >= sample_times[-1]:
                break
            time.sleep(min(0.05, max(0.0, sample_times[-1] - elapsed)))
        if proc.poll() is None:
            record["terminated_by"] = terminate_group(proc, grace_s)
        else:
            record["terminated_by"] = "already_exited"
        record["exit_code"] = proc.poll()
        record["wall_s"] = round(time.monotonic() - t0, 3)
        record["completed_all_samples"] = idx >= len(sample_times)
        return record
    finally:
        if proc is not None and proc.poll() is None:
            try:
                terminate_group(proc, grace_s)
            except Exception:  # cleanup must never mask the real error
                pass


def summarise(runs: list[dict], sample_times: list[float]) -> dict:
    """Median/min/max per metric per scheduled sample time, across runs.

    Samples are matched to scheduled slots by index (the i-th recorded
    sample is the i-th scheduled time, provided the process stayed
    alive); the actual elapsed t_s is preserved per sample in the JSON.
    """
    by_t: dict[str, dict] = {}
    for idx, t in enumerate(sample_times):
        picked = [r["samples"][idx] for r in runs if len(r["samples"]) > idx]
        entry: dict = {}
        for metric in METRICS:
            values = [v for s in picked
                      if (v := metric_kib(s, metric)) is not None]
            if values:
                entry[metric] = {
                    "median_kib": round(statistics.median(values), 1),
                    "min_kib": round(min(values), 1),
                    "max_kib": round(max(values), 1),
                    "n": len(values),
                }
        threads = [s["threads"] for s in picked if s.get("threads") is not None]
        cpu_last = [s["cpu_interval_pct"] for s in picked
                    if s.get("cpu_interval_pct") is not None]
        if threads:
            entry["threads"] = {"median": statistics.median(threads), "n": len(threads)}
        if cpu_last:
            entry["cpu_interval_pct"] = {
                "median": round(statistics.median(cpu_last), 2), "n": len(cpu_last)}
        by_t[str(int(t)) if float(t).is_integer() else str(t)] = entry
    peaks = [max((s["vmhwm_kib"] for s in r["samples"] if s.get("vmhwm_kib")), default=None)
             for r in runs]
    peaks = [p for p in peaks if p is not None]
    peak_summary = None
    if peaks:
        peak_summary = {
            "median_kib": round(statistics.median(peaks), 1),
            "min_kib": round(min(peaks), 1), "max_kib": round(max(peaks), 1),
            "n": len(peaks),
        }
    return {"by_sample_s": by_t, "peak_vmhwm_kib": peak_summary}


def observed_for_budget(summary: dict, runs: list[dict], metric: str,
                        sample_times: list[float]) -> float | None:
    """Observed MiB for a budget check.

    vmhwm: median across runs of each run's maximum sampled VmHWM.
    Others: median across runs at the final scheduled sample time
    (last sample per run if the process exited early still counts
    only when it reached that slot; otherwise None).
    """
    if metric == "vmhwm":
        peak = summary.get("peak_vmhwm_kib")
        return kib_to_mib(peak["median_kib"]) if peak else None
    last_key = str(int(sample_times[-1])) if float(sample_times[-1]).is_integer() \
        else str(sample_times[-1])
    entry = summary.get("by_sample_s", {}).get(last_key, {})
    cell = entry.get(metric)
    return kib_to_mib(cell["median_kib"]) if cell else None


def check_budgets(budgets: list[tuple[str, float]], tolerance_pct: float,
                  summary: dict, runs: list[dict],
                  sample_times: list[float]) -> list[dict]:
    results = []
    for metric, budget_mib in budgets:
        observed = observed_for_budget(summary, runs, metric, sample_times)
        limit = round(budget_mib * (1.0 + tolerance_pct / 100.0), 3)
        if observed is None:
            status = "NO_DATA"
        elif observed <= budget_mib:
            status = "PASS"
        elif observed <= limit:
            status = "PASS_WITHIN_TOLERANCE"
        else:
            status = "FAIL"
        results.append({
            "metric": metric, "budget_mib": budget_mib,
            "tolerance_pct": tolerance_pct, "limit_mib": limit,
            "observed_mib": observed, "status": status,
        })
    return results


def fmt_mib(kib: float | None) -> str:
    return "-" if kib is None else f"{kib / KIB_PER_MIB:.1f}"


def markdown_summary(result: dict) -> str:
    env = result["env"]
    lines = [
        f"# Memory benchmark — {env.get('label') or 'run'}",
        "",
        f"- Binary: `{env['binary']['path']}` "
        f"({env['binary']['size_bytes']} bytes, sha256 "
        f"`{(env['binary']['sha256'] or 'skipped')[:16]}…`)",
        f"- Git: `{env['git_rev']}` dirty={env['git_dirty']} · "
        f"Kernel: {env['os']} {env['os_release']} {env['machine']} · "
        f"CPUs: {env['cpu_count']}",
        f"- Display: DISPLAY={env['display']['DISPLAY']} "
        f"WAYLAND_DISPLAY={env['display']['WAYLAND_DISPLAY']} · "
        f"Profile: {env['profile_mode']} · "
        f"Runs: {len(result['runs'])}/{env['runs_requested']} · "
        f"Samples (s): {', '.join(str(s) for s in env['samples_s'])}",
        "",
        "| t (s) | RSS med MiB | PSS med MiB | Private med MiB | "
        "VmHWM med MiB | Threads med | Idle CPU % (interval) |",
        "|---|---|---|---|---|---|---|",
    ]
    for t_key, entry in result["summary"]["by_sample_s"].items():
        def cell(metric: str) -> str:
            c = entry.get(metric)
            return fmt_mib(c["median_kib"]) if c else "-"
        thr = entry.get("threads", {}).get("median", "-")
        cpu = entry.get("cpu_interval_pct", {}).get("median", "-")
        cpu_s = "-" if cpu == "-" else f"{cpu:.1f}"
        lines.append(
            f"| {t_key} | {cell('rss')} | {cell('pss')} | {cell('private')} "
            f"| {cell('vmhwm')} | {thr} | {cpu_s} |")
    peak = result["summary"].get("peak_vmhwm_kib")
    if peak:
        lines += ["", f"Peak VmHWM across samples (median of per-run maxima): "
                      f"{fmt_mib(peak['median_kib'])} MiB "
                      f"(min {fmt_mib(peak['min_kib'])}, max {fmt_mib(peak['max_kib'])})"]
    budgets = result.get("budgets") or []
    if budgets:
        lines += ["", "## Budgets", "",
                  "| Metric | Budget MiB | Limit (+tolerance) MiB | Observed MiB | Status |",
                  "|---|---|---|---|---|"]
        for b in budgets:
            obs = "-" if b["observed_mib"] is None else f"{b['observed_mib']:.1f}"
            lines.append(f"| {b['metric']} | {b['budget_mib']} | {b['limit_mib']} "
                         f"| {obs} | {b['status']} |")
    return "\n".join(lines) + "\n"


COMPARE_METRICS = ["rss", "pss", "private", "vmhwm", "anonymous"]


def load_result(path: str) -> dict:
    with open(path, encoding="utf-8") as fh:
        data = json.load(fh)
    if not isinstance(data, dict) or "summary" not in data or "env" not in data:
        raise ValueError(f"{path}: not a memory_bench.py JSON result "
                         "(missing env/summary)")
    return data


def compare_markdown(before: dict, after: dict) -> str:
    b_env, a_env = before["env"], after["env"]
    lines = [
        "# Memory compare (median across runs, MiB)",
        "",
        f"- Before: `{before.get('path_hint', '')}` git={b_env.get('git_rev')} "
        f"binary={b_env['binary']['path']} sha256="
        f"`{(b_env['binary'].get('sha256') or 'skipped')[:12]}…`",
        f"- After: git={a_env.get('git_rev')} "
        f"binary={a_env['binary']['path']} sha256="
        f"`{(a_env['binary'].get('sha256') or 'skipped')[:12]}…`",
        "",
        "| Metric | Sample t (s) | Before MiB | After MiB | Change MiB | Change % |",
        "|---|---|---|---|---|---|",
    ]
    b_by = before["summary"].get("by_sample_s", {})
    a_by = after["summary"].get("by_sample_s", {})
    for t_key in b_by:
        if t_key not in a_by:
            continue
        for metric in COMPARE_METRICS:
            b_cell = b_by[t_key].get(metric)
            a_cell = a_by[t_key].get(metric)
            if not b_cell or not a_cell:
                continue
            b_mib = b_cell["median_kib"] / KIB_PER_MIB
            a_mib = a_cell["median_kib"] / KIB_PER_MIB
            delta = a_mib - b_mib
            pct = (100.0 * delta / b_mib) if b_mib else 0.0
            lines.append(
                f"| {METRIC_LABELS[metric]} | {t_key} | {b_mib:.1f} | {a_mib:.1f} "
                f"| {delta:+.1f} | {pct:+.1f}% |")
    b_peak = before["summary"].get("peak_vmhwm_kib")
    a_peak = after["summary"].get("peak_vmhwm_kib")
    if b_peak and a_peak:
        b_mib = b_peak["median_kib"] / KIB_PER_MIB
        a_mib = a_peak["median_kib"] / KIB_PER_MIB
        delta = a_mib - b_mib
        pct = (100.0 * delta / b_mib) if b_mib else 0.0
        lines.append(f"| Peak VmHWM (per-run max) | all | {b_mib:.1f} | {a_mib:.1f} "
                     f"| {delta:+.1f} | {pct:+.1f}% |")
    return "\n".join(lines) + "\n"


def parse_times(text: str) -> list[float]:
    times = []
    for part in text.split(","):
        part = part.strip()
        if not part:
            continue
        value = float(part)
        if value <= 0:
            raise argparse.ArgumentTypeError(f"sample time must be > 0: {part!r}")
        times.append(value)
    if not times:
        raise argparse.ArgumentTypeError("at least one sample time required")
    return sorted(set(times))


def parse_budget(text: str) -> tuple[str, float]:
    metric, sep, value = text.partition("=")
    metric = metric.strip().lower()
    if not sep or metric not in METRICS:
        raise argparse.ArgumentTypeError(
            f"budget must be metric=value with metric in {','.join(METRICS)}: {text!r}")
    try:
        mib = float(value)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"budget value not a number: {text!r}") from exc
    if mib < 0:
        raise argparse.ArgumentTypeError(f"budget must be >= 0: {text!r}")
    return metric, mib


def parse_env(text: str) -> tuple[str, str]:
    key, sep, value = text.partition("=")
    if not sep or not key.strip():
        raise argparse.ArgumentTypeError(f"env must be KEY=VAL: {text!r}")
    return key.strip(), value


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="memory_bench.py",
        description="Sample RSS/PSS/Private/VmHWM/threads/idle-CPU of a "
                    "binary launched with an isolated HOME (Linux /proc).",
        epilog="Target args after '--' are passed to the binary verbatim, "
               "e.g.: memory_bench.py /bin/sleep -- 30")
    p.add_argument("binary", nargs="?", help="path to the binary to launch "
                                              "(omit only with --compare)")
    p.add_argument("--compare", nargs=2, metavar=("BEFORE.json", "AFTER.json"),
                   help="compare two earlier JSON results and print a "
                        "Before/After/Change table; no binary is launched")
    p.add_argument("--runs", type=int, default=5, help="repetitions (default 5)")
    p.add_argument("--samples", type=parse_times, default=None,
                   metavar="S1,S2,...",
                   help="sample times in seconds after launch "
                        "(default 2,5,10,30,60)")
    p.add_argument("--label", default="run", help="scenario label stored in "
                                                   "JSON/Markdown (default 'run')")
    p.add_argument("--profile-dir", help="use this existing directory as HOME "
                                         "for every run (warm profile, kept)")
    p.add_argument("--reuse-profile", action="store_true",
                   help="share one temp HOME across runs (warm-ish, removed "
                        "afterwards unless --keep-profile)")
    p.add_argument("--keep-profile", action="store_true",
                   help="do not delete temp HOME(s) after the runs")
    p.add_argument("--env", action="append", default=[], type=parse_env,
                   metavar="KEY=VAL", help="extra environment for the target "
                                           "(repeatable; DISPLAY etc. are "
                                           "always passed through)")
    p.add_argument("--budget-mib", action="append", default=[], type=parse_budget,
                   metavar="METRIC=MiB",
                   help="budget gate, repeatable; METRIC in "
                        "rss,pss,private,vmhwm,anonymous,swap")
    p.add_argument("--budget-tolerance-pct", type=float, default=10.0,
                   help="percent over budget still allowed before FAIL "
                        "(default 10)")
    p.add_argument("--output", help="write JSON result to this path")
    p.add_argument("--markdown", help="also write the Markdown summary to "
                                      "this path (always printed to stdout)")
    p.add_argument("--grace-s", type=float, default=5.0,
                   help="SIGTERM grace before SIGKILL per run (default 5)")
    p.add_argument("--skip-hash", action="store_true",
                   help="skip sha256 of the binary (large binaries)")
    return p


def main(argv: list[str] | None = None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    # Split target args at the first bare '--' before argparse sees them.
    target_args: list[str] = []
    if "--" in argv:
        cut = argv.index("--")
        target_args = argv[cut + 1:]
        argv = argv[:cut]
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.runs < 1:
        parser.error("--runs must be >= 1")
    if args.grace_s < 0:
        parser.error("--grace-s must be >= 0")
    sample_times = args.samples or [2.0, 5.0, 10.0, 30.0, 60.0]

    if args.compare:
        try:
            before = load_result(args.compare[0])
            after = load_result(args.compare[1])
        except (OSError, ValueError, json.JSONDecodeError) as exc:
            print(f"error: {exc}", file=sys.stderr)
            return EXIT_ERROR
        before["path_hint"] = args.compare[0]
        text = compare_markdown(before, after)
        if args.markdown:
            with open(args.markdown, "w", encoding="utf-8") as fh:
                fh.write(text)
        if args.output:
            with open(args.output, "w", encoding="utf-8") as fh:
                fh.write(text)
        print(text, end="")
        return EXIT_OK

    if not args.binary:
        parser.error("binary is required (or use --compare BEFORE AFTER)")
    if not os.path.isabs(args.binary):
        found = shutil.which(args.binary)
        args.binary = found or args.binary
    if not os.path.isfile(args.binary) or not os.access(args.binary, os.X_OK):
        print(f"error: binary not executable: {args.binary}", file=sys.stderr)
        return EXIT_ERROR
    if not sys.platform.startswith("linux"):
        print("error: this tool requires Linux /proc", file=sys.stderr)
        return EXIT_ERROR
    try:
        clk_tck = os.sysconf("SC_CLK_TCK")
    except (ValueError, OSError):
        clk_tck = 100
    extra_env: dict[str, str] = {}
    for key, value in args.env:
        extra_env[key] = value
    if args.profile_dir:
        profile_mode = "fixed-dir"
    elif args.reuse_profile:
        profile_mode = "shared-temp"
    else:
        profile_mode = "fresh-per-run"
    env_args = {"label": args.label, "profile_mode": profile_mode,
                "runs": args.runs, "samples": sample_times,
                "target_args": target_args, "clk_tck": clk_tck,
                "skip_hash": args.skip_hash}
    env_block = build_env_block(args.binary, env_args)

    shared_home = None
    if args.profile_dir:
        os.makedirs(args.profile_dir, exist_ok=True)
        shared_home = os.path.abspath(args.profile_dir)
    elif args.reuse_profile:
        shared_home = tempfile.mkdtemp(prefix="gosh-bench-home-")

    runs: list[dict] = []
    temp_homes: list[str] = []
    try:
        for i in range(1, args.runs + 1):
            if shared_home:
                home = shared_home
            else:
                home = tempfile.mkdtemp(prefix="gosh-bench-home-")
                temp_homes.append(home)
            try:
                record = run_one(args.binary, target_args, i, sample_times,
                                 home, extra_env, args.grace_s, clk_tck)
            except OSError as exc:
                print(f"error: failed to launch {args.binary}: {exc}",
                      file=sys.stderr)
                return EXIT_ERROR
            runs.append(record)
            print(f"run {i}/{args.runs}: pid={record.get('pid')} "
                  f"samples={len(record['samples'])} "
                  f"terminated={record.get('terminated_by')}", file=sys.stderr)
    finally:
        if shared_home and profile_mode == "shared-temp" and not args.keep_profile:
            shutil.rmtree(shared_home, ignore_errors=True)
        if not args.keep_profile:
            for home in temp_homes:
                shutil.rmtree(home, ignore_errors=True)

    summary = summarise(runs, sample_times)
    budgets = check_budgets(args.budget_mib, args.budget_tolerance_pct,
                            summary, runs, sample_times)
    result = {
        "schema_version": SCHEMA_VERSION,
        "tool": {"name": TOOL_NAME, "version": TOOL_VERSION,
                 "python_version": platform.python_version()},
        "env": env_block, "runs": runs, "summary": summary,
        "budgets": budgets,
    }
    if args.output:
        with open(args.output, "w", encoding="utf-8") as fh:
            json.dump(result, fh, indent=2)
            fh.write("\n")
    md = markdown_summary(result)
    if args.markdown:
        with open(args.markdown, "w", encoding="utf-8") as fh:
            fh.write(md)
    print(md, end="")
    if any(b["status"] in ("FAIL", "NO_DATA") for b in budgets):
        return EXIT_BUDGET_FAIL
    return EXIT_OK


if __name__ == "__main__":
    sys.exit(main())





