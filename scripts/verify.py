#!/usr/bin/env python3
"""Run every check that the website quotes and write its data files.

1. `cargo test`: unit, fixture, CLI, robustness and redaction tests
2. the redaction catch rate          → web/src/data/redaction.json
3. the held-out Loghub evaluation    → web/src/data/heldout.json
4. a quick speed and memory benchmark → web/src/data/benchmarks-ci.json
5. what ran, where and on which commit → web/src/data/verified.json

The website workflow runs this before every deploy, so the numbers on the site
always come from the commit that is live. Run it locally the same way.

Usage: [KOMP_BASELINE=path/to/old/komp] python3 scripts/verify.py
"""
import json
import os
import platform
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "web" / "src" / "data"


def run(*args, env=None):
    print("$", " ".join(args), flush=True)
    result = subprocess.run(args, cwd=ROOT, env={**os.environ, **(env or {})}, capture_output=True, text=True)
    sys.stdout.write(result.stdout[-4000:])
    if result.returncode != 0:
        sys.stderr.write(result.stderr[-4000:])
        raise SystemExit(f"failed: {' '.join(args)}")
    return result.stdout + result.stderr


def main():
    tests = run("cargo", "test", "--locked", "--release", env={"KOMP_REDACTION_JSON": str(DATA / "redaction.json")})
    passed = sum(int(n) for n in re.findall(r"test result: ok\. (\d+) passed", tests))

    run("cargo", "build", "--release", "--locked")
    # KOMP_BASELINE: another komp binary (CI uses the latest release) to compare with.
    baseline = ["--baseline", os.environ["KOMP_BASELINE"]] if os.environ.get("KOMP_BASELINE") else []
    run(sys.executable, "scripts/eval_loghub.py", *baseline)
    run(sys.executable, "scripts/benchmark.py", "--quick", "--out", str(DATA / "benchmarks-ci.json"))

    commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    server, repo, run_id = (os.environ.get(k) for k in ("GITHUB_SERVER_URL", "GITHUB_REPOSITORY", "GITHUB_RUN_ID"))
    verified = {
        "at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%MZ"),
        "commit": commit,
        "runUrl": f"{server}/{repo}/actions/runs/{run_id}" if run_id else None,
        "where": "GitHub Actions" if run_id else f"{platform.system()} {platform.machine()} (local)",
        "testsPassed": passed,
    }
    (DATA / "verified.json").write_text(json.dumps(verified, indent=1) + "\n")
    print(f"{passed} tests passed; wrote {DATA.relative_to(ROOT)}/verified.json")


if __name__ == "__main__":
    main()
