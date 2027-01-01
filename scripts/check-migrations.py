#!/usr/bin/env python3
"""Verify the append-only SQLite migration history using SQLx's SHA-384 checksums."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "docs" / "migration-map.json"


def migration_history(files):
    history = {}
    versions = set()
    for path in sorted(files):
        match = re.fullmatch(r"(\d{4,})_[a-zA-Z0-9_]+\.sql", path.name)
        if not match:
            raise ValueError(f"Invalid migration filename {path.name}")
        version = int(match[1])
        if version in versions:
            raise ValueError(f"Duplicate migration version {version}")
        versions.add(version)
        history[path.name] = hashlib.sha384(path.read_bytes()).hexdigest()
    if not history:
        raise ValueError("SQLite migration directory is empty")
    return history


def verify(previous, current, append=False):
    errors = []
    for name, checksum in previous.items():
        if name not in current:
            errors.append(f"Missing migration {name}")
        elif current[name] != checksum:
            errors.append(f"Checksum changed for {name}")
    latest = max((int(name.split("_")[0]) for name in previous), default=-1)
    for name in current.keys() - previous.keys():
        if int(name.split("_")[0]) <= latest:
            errors.append(f"Migration must follow version {latest}: {name}")
        elif not append:
            errors.append(f"Unregistered migration {name} (run with --write)")
    return sorted(errors)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="Register new migrations only")
    args = parser.parse_args()
    try:
        previous = json.loads(MANIFEST.read_text(encoding="utf-8"))
        current = migration_history((ROOT / "migrations").glob("*.sql"))
        errors = verify(previous, current, args.write)
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        return 1
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    if args.write:
        MANIFEST.write_text(json.dumps(current, indent=2) + "\n", encoding="utf-8")
    print(f"Verified {len(current)} SQLite migrations")
    return 0


if __name__ == "__main__":
    sys.exit(main())
