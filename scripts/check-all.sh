#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "$ROOT_DIR/scripts/lux-env.sh"
cd "$ROOT_DIR"

cargo build --workspace --locked
cargo test --workspace --locked --all-targets
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
bash -n scripts/*.sh
bash -n scripts/lib/*.sh
scripts/check-api-types.sh
scripts/check-proxy-config.sh
python3 -m unittest tools/compatibility-probe/test_probe.py
python3 -m unittest tools/catalog-fixture/test_generator.py
python3 scripts/check-migrations.py
python3 -m unittest tools/migration-map/test_migrations.py
python3 scripts/check-arch-boundaries.py
python3 -m unittest tools/arch-boundaries/test_boundaries.py

pnpm --dir web install --frozen-lockfile
pnpm --dir web test
pnpm --dir web build
