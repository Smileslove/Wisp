#!/usr/bin/env python3
"""Launch an isolated native process, record renderer-ready time/RSS, then stop it.

This is a startup probe, not a native input or IME test. It never opens the default
note store and does not synthesize user interface events. Requires macOS or Linux ps.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--runs", type=int, default=3)
    args = parser.parse_args()
    results = []
    for _ in range(args.runs):
        with tempfile.TemporaryDirectory(prefix="wisp-native-probe-") as directory:
            root = Path(directory)
            log_path = root / "startup.log"
            with log_path.open("w", encoding="utf-8") as log:
                start = time.perf_counter()
                process = subprocess.Popen(
                    [str(args.binary.resolve()), "--data-dir", str(root / "notes")],
                    stdout=log, stderr=subprocess.STDOUT,
                    env={**os.environ, "NO_COLOR": "1"},
                )
                try:
                    deadline = start + 20
                    while "Native Wisp window and WinC renderer are ready" not in log_path.read_text(encoding="utf-8"):
                        if process.poll() is not None or time.perf_counter() > deadline:
                            raise RuntimeError(log_path.read_text(encoding="utf-8") or "native launch timed out")
                        time.sleep(0.01)
                    ready_ms = (time.perf_counter() - start) * 1000
                    time.sleep(2)
                    rss_kib = int(subprocess.check_output(
                        ["ps", "-o", "rss=", "-p", str(process.pid)], text=True
                    ).strip())
                    if not (root / "notes/config.toml").is_file():
                        raise RuntimeError("initial autosave did not finish")
                    results.append({"renderer_ready_ms": round(ready_ms, 2), "rss_after_2s_kib": rss_kib})
                finally:
                    process.terminate()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
    result = {"binary_bytes": args.binary.stat().st_size, "runs": results}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
