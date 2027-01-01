#!/usr/bin/env bash
# Scan the index, including newly added files, without reading local config or data.
set -euo pipefail
umask 077
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source scripts/lux-env.sh
snapshot="$(mktemp -d "${LUX_ROOT}/.tmp/secrets.XXXXXX")"
trap 'rm -rf -- "$snapshot"' EXIT
git checkout-index --all --prefix="$snapshot/"
cd "$snapshot"
gitleaks dir --no-banner --redact=100 --config .gitleaks.toml .
