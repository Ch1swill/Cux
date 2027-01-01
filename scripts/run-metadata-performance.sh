#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

source scripts/lux-env.sh

benchmark="${1:-concurrency}"
case "$benchmark" in
  concurrency)
    test_filter=lux_531_metadata_concurrency_benchmark
    ;;
  legacy)
    test_filter=lux_200_metadata_pipeline_benchmark
    ;;
  *)
    echo "usage: $0 [concurrency|legacy]" >&2
    exit 2
    ;;
esac

LUX_METADATA_BENCHMARK_RUSTC_VERSION="$(rustc --version)" cargo test --release --locked \
  --features performance-benchmarks \
  --test performance \
  "$test_filter" \
  -- \
  --ignored \
  --nocapture \
  --test-threads=1
