#!/usr/bin/env python3
"""Offline by default. Optional isolated, bounded diagnostics via the trusted Rust adapters."""
import argparse
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", nargs="?", choices=["nebius", "gemini", "meko"])
    parser.add_argument("--authorized-free-tier", action="store_true",
                        help="Only after explicit authorization and checking the project's free quota")
    args = parser.parse_args()
    if not args.authorized_free_tier or not args.target:
        print("Offline plan only. No calls. nebius = one synthetic extraction, gemini = one synthetic extraction, meko = one inventory GET.")
        return 0
    return subprocess.run(
        ["cargo", "run", "--offline", "--quiet", "--bin", "chartlock-diagnostic",
         "--", args.target, "--authorized-free-tier"],
        cwd=Path(__file__).resolve().parents[1], check=False
    ).returncode


if __name__ == "__main__":
    raise SystemExit(main())
