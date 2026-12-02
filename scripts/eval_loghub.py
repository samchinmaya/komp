#!/usr/bin/env python3
"""Measure komp on public logs it was never tuned on, and write web/src/data/heldout.json.

The logs are the 2,000-line samples from Loghub (https://github.com/logpai/loghub),
16 systems from supercomputers to phones. Loghub also publishes the true event
template of every line, written by people, so we can check what komp kept
without choosing the facts ourselves:

- a template counts as kept when every fixed word of it (the parts that are not
  `<*>`) still appears in komp's summary;
- a template counts as a problem when its lines are errors or warnings, by
  Loghub's level column or by words such as "error", "fail" or "denied".

The datasets are split in two. komp's parser was improved by looking at the
"tuning" half only (their line formats were new to it). The "held-out" half was
not looked at while changing komp, so its numbers are the fair estimate for
logs komp has never seen.

The logs are downloaded into .cache/loghub on first run, not committed: Loghub
is free for research use and asks to be cited, see the URL above.

Usage: cargo build --release && python3 scripts/eval_loghub.py [--check] [--baseline OLD_KOMP]
--check      exit non-zero if any dataset drops below the floors in FLOORS, write nothing
--baseline   also measure another komp binary (e.g. the last release) for comparison
"""
import csv
import json
import math
import re
import subprocess
import sys
import time
import urllib.request
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KOMP = ROOT / "target" / "release" / ("komp.exe" if sys.platform == "win32" else "komp")
CACHE = ROOT / ".cache" / "loghub"
OUT = ROOT / "web" / "src" / "data" / "heldout.json"
BASE = "https://raw.githubusercontent.com/logpai/loghub/master"

DATASETS = [
    ("Android", "Android phone", "tuning"),
    ("Apache", "Apache web server", "tuning"),
    ("BGL", "Blue Gene/L supercomputer", "tuning"),
    ("Hadoop", "Hadoop MapReduce", "tuning"),
    ("HDFS", "HDFS storage", "tuning"),
    ("HealthApp", "Health app", "tuning"),
    ("HPC", "HPC cluster", "tuning"),
    ("Linux", "Linux syslog", "tuning"),
    ("Mac", "macOS system log", "held-out"),
    ("OpenSSH", "OpenSSH server", "held-out"),
    ("OpenStack", "OpenStack", "held-out"),
    ("Proxifier", "Proxifier", "held-out"),
    ("Spark", "Spark", "held-out"),
    ("Thunderbird", "Thunderbird supercomputer", "held-out"),
    ("Windows", "Windows CBS", "held-out"),
    ("Zookeeper", "ZooKeeper", "held-out"),
]

# What every dataset must stay above for --check (CI). Set a little under the
# current results so a real regression fails while small template shifts do not.
FLOORS = {"reduction": 90.0, "problemsKept": 85.0}

PROBLEM_LEVEL = re.compile(r"(?i)^(e|w|f|error|err|warn|warning|fatal|severe|critical|crit|alert|emerg|failure|failed)$")
PROBLEM_WORDS = re.compile(r"(?i)\b(error|errors|fail|failed|failure|fatal|exception|denied|refused|invalid|timeout|timed out|unable|cannot|can't|panic|abort|killed|break-in)\b")
EDGE = "[](){}<>:;,.=\"'|!?#@/\\"


def fetch(name):
    CACHE.mkdir(parents=True, exist_ok=True)
    paths = []
    for suffix in ("_2k.log", "_2k.log_structured.csv"):
        path = CACHE / f"{name}{suffix}"
        if not path.exists():
            with urllib.request.urlopen(f"{BASE}/{name}/{name}{suffix}", timeout=60) as r:
                path.write_bytes(r.read())
        paths.append(path)
    return paths


def words(template):
    """The fixed words of a template: what a reader needs to recognise the event."""
    out = []
    for raw in template.split():
        if "<*>" in raw:
            continue
        word = raw.strip(EDGE)
        if len(word) >= 2 and re.search(r"[A-Za-z]", word):
            out.append(word)
    return out


def tokens(chars):
    return math.ceil(chars / 4)


def evaluate(name, label, split, komp=KOMP):
    log, structured = fetch(name)
    text = log.read_text(encoding="utf-8", errors="replace")
    templates = {}
    with structured.open(encoding="utf-8", errors="replace", newline="") as f:
        for row in csv.DictReader(f):
            t = templates.setdefault(row["EventId"], {"template": row["EventTemplate"], "lines": 0, "problem": False})
            t["lines"] += 1
            level = (row.get("Level") or "").strip()
            if PROBLEM_LEVEL.match(level) or PROBLEM_WORDS.search(row["EventTemplate"]):
                t["problem"] = True

    start = time.perf_counter()
    run = subprocess.run([str(komp), str(log)], capture_output=True, text=True, encoding="utf-8")
    ms = (time.perf_counter() - start) * 1000
    if run.returncode != 0:
        raise SystemExit(f"komp failed on {name}: {run.stderr.strip()}")
    summary = run.stdout

    kept = problems = problems_kept = checked = 0
    missed = []
    for t in templates.values():
        fixed = words(t["template"])
        if not fixed:
            continue  # a template of only variables says nothing to check
        checked += 1
        ok = all(w in summary for w in fixed)
        kept += ok
        if t["problem"]:
            problems += 1
            problems_kept += ok
            if not ok:
                missed.append(t["template"][:160])

    before, after = tokens(len(text)), tokens(len(summary))
    return {
        "key": name,
        "label": label,
        "split": split,
        "lines": text.count("\n") + (0 if text.endswith("\n") else 1),
        "tokensBefore": before,
        "tokensAfter": after,
        "reduction": round(100 * (1 - after / before), 1),
        "templates": checked,
        "templatesKept": kept,
        "problems": problems,
        "problemsKept": problems_kept,
        "ms": round(ms, 1),
        "missedProblems": missed,
    }


def totals(results):
    def sums(rows):
        t = {k: sum(r[k] for r in rows) for k in
             ("lines", "tokensBefore", "tokensAfter", "templates", "templatesKept", "problems", "problemsKept")}
        t["reduction"] = round(100 * (1 - t["tokensAfter"] / t["tokensBefore"]), 1)
        return t
    out = sums(results)
    for split in ("tuning", "held-out"):
        out[split] = sums([r for r in results if r["split"] == split])
    return out


def main():
    if not KOMP.exists():
        raise SystemExit("build first: cargo build --release")
    check = "--check" in sys.argv
    version = subprocess.run([str(KOMP), "--version"], capture_output=True, text=True).stdout.split()[-1]
    commit = subprocess.run(["git", "rev-parse", "--short", "HEAD"], capture_output=True, text=True, cwd=ROOT).stdout.strip()

    results = [evaluate(*d) for d in DATASETS]
    total = totals(results)

    print(f"{'dataset':<12} {'lines':>5} {'tokens':>15} {'saved':>6} {'templates':>10} {'problems':>9} {'ms':>6}")
    failures = []
    for r in results:
        print(
            f"{r['key']:<12} {r['lines']:>5} {r['tokensBefore']:>7}→{r['tokensAfter']:<7} {r['reduction']:>5}% "
            f"{r['templatesKept']:>4}/{r['templates']:<5} {r['problemsKept']:>4}/{r['problems']:<4} {r['ms']:>6}"
        )
        for m in r["missedProblems"]:
            print(f"    missed: {m}")
        share = 100 * r["problemsKept"] / r["problems"] if r["problems"] else 100.0
        if r["reduction"] < FLOORS["reduction"] or share < FLOORS["problemsKept"]:
            failures.append(f"{r['key']}: {r['reduction']}% smaller, {share:.0f}% of problem templates kept")
    print(
        f"{'all':<12} {total['lines']:>5} {total['tokensBefore']:>7}→{total['tokensAfter']:<7} {total['reduction']:>5}% "
        f"{total['templatesKept']:>4}/{total['templates']:<5} {total['problemsKept']:>4}/{total['problems']:<4}"
    )

    for split in ("tuning", "held-out"):
        t = total[split]
        print(f"{split:<12} {t['reduction']}% smaller, templates {t['templatesKept']}/{t['templates']}, "
              f"problems {t['problemsKept']}/{t['problems']}")

    if check:
        if failures:
            raise SystemExit("below the floors:\n  " + "\n  ".join(failures))
        return

    for r in results:
        del r["missedProblems"]
    baseline = None
    if "--baseline" in sys.argv:
        old = Path(sys.argv[sys.argv.index("--baseline") + 1]).resolve()
        old_version = subprocess.run([str(old), "--version"], capture_output=True, text=True).stdout.split()[-1]
        old_total = totals([evaluate(*d, komp=old) for d in DATASETS])
        baseline = {"komp": old_version, "total": old_total}
        print(f"baseline {old_version}: {old_total['reduction']}% smaller, problems "
              f"{old_total['problemsKept']}/{old_total['problems']}, held-out problems "
              f"{old_total['held-out']['problemsKept']}/{old_total['held-out']['problems']}")
    OUT.write_text(json.dumps({
        "recorded": date.today().isoformat(),
        "komp": version,
        "commit": commit,
        "source": "https://github.com/logpai/loghub",
        "datasets": results,
        "total": total,
        "baseline": baseline,
    }, indent=1, ensure_ascii=False) + "\n")
    print(f"wrote {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
