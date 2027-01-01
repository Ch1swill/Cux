"""Regression tests for the append-only SQLite migration history."""

import hashlib
import importlib.util
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("migrations", ROOT / "scripts" / "check-migrations.py")
migrations = importlib.util.module_from_spec(spec)
spec.loader.exec_module(migrations)


class MigrationTests(unittest.TestCase):
    previous = {"0001_first.sql": "a", "0003_third.sql": "b"}

    def test_historical_gaps_are_allowed(self):
        self.assertEqual(migrations.verify(self.previous, self.previous), [])

    def test_only_newer_versions_can_be_registered(self):
        added = {**self.previous, "0004_later.sql": "c"}
        self.assertTrue(migrations.verify(self.previous, added))
        self.assertEqual(migrations.verify(self.previous, added, append=True), [])
        filled = {**self.previous, "0002_inserted.sql": "c"}
        self.assertTrue(migrations.verify(self.previous, filled, append=True))

    def test_write_cannot_delete_or_change_history(self):
        for changed in [{}, {**self.previous, "0001_first.sql": "changed"}]:
            self.assertTrue(migrations.verify(self.previous, changed, append=True))

    def test_checksum_and_duplicate_version(self):
        path = next((ROOT / "migrations").glob("0001_*.sql"))
        self.assertEqual(migrations.migration_history([path])[path.name],
                         hashlib.sha384(path.read_bytes()).hexdigest())
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            migrations.migration_history([path, path])

    def test_empty_and_invalid_migrations_are_rejected(self):
        for paths in [[], [Path("no_version.sql")]]:
            with self.assertRaises(ValueError):
                migrations.migration_history(paths)
