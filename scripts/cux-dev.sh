#!/usr/bin/env bash
# Local development on x86_64 Linux / WSL. Never use the NAS compose file.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source scripts/lux-env.sh
export npm_config_cache="$XDG_CACHE_HOME/npm"
export XDG_DATA_HOME="$XDG_CACHE_HOME/data" XDG_STATE_HOME="$XDG_CACHE_HOME/state"
tools="$PNPM_HOME/devtools"
export PATH="$tools/node_modules/.bin:$PATH"

# Some WSL installations have the Rust toolchain but no rustup shims.
if ! command -v cargo >/dev/null; then
  toolchains=("$HOME"/.rustup/toolchains/*/bin/cargo)
  if [[ ${#toolchains[@]} != 1 || ! -x "${toolchains[0]}" ]]; then
    echo "Add the Rust stable toolchain to PATH first." >&2
    exit 1
  fi
  export PATH="${toolchains[0]%/cargo}:$PATH"
fi

case "${1:-dev}" in
  setup)
    npm install --prefix "$tools" --no-audit --no-fund --save-exact node-linux-x64@22.24.0 pnpm@11.9.0
    pnpm --dir web install --frozen-lockfile
    pnpm --dir web build
    cargo build --workspace --locked
    exit 0
    ;;
  exec)
    shift
    exec "$@"
    ;;
  dev|serve) ;;
  *) echo "Usage: $0 [setup|dev|serve|exec COMMAND ...]" >&2; exit 2 ;;
esac

if [[ ! -x "$tools/node_modules/.bin/node" || ! -x web/node_modules/.bin/vite ]]; then
  echo "Run ./scripts/cux-dev.sh setup first." >&2
  exit 1
fi

umask 077
export LUX_CONFIG_DIR="$LUX_ROOT/data/cux-dev"
export LUX_HTTP_ADDR=127.0.0.1:18097 LUX_API_ORIGIN=http://127.0.0.1:18097
export LUX_DISCOVERY_BIND_ADDR=127.0.0.1:0 LUX_WEB_DIR="$LUX_ROOT/web/dist"
export LUX_HEX_PLAYBACK_ADDR=off
unset LUX_DISCOVERY_ADVERTISE_URL LUX_HEX_CONFIG LUX_HEX_DATA_DIR LUX_HEX_DB
unset HEXGATE_CONFIG HEXGATE_DATA_DIR HEXGATE_DB
mkdir -p "$LUX_CONFIG_DIR"
exec 9>"$LUX_CONFIG_DIR/dev.lock"
flock -n 9 || { echo "Cux dev is already running." >&2; exit 1; }
if [[ "${1:-dev}" == dev ]]; then
  cargo build --workspace --locked
elif [[ ! -x "$CARGO_TARGET_DIR/debug/luxd" ]]; then
  echo "Run ./scripts/cux-dev.sh setup first." >&2
  exit 1
fi

# Keep both processes attached to this shell, including during setup restarts.
pids=()
cleanup() {
  if (( ${#pids[@]} )); then
    kill "${pids[@]}" 2>/dev/null || true
    wait || true
  fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
"$CARGO_TARGET_DIR/debug/luxd" &
pids+=("$!")
for ((i=0; i<120; i++)); do
  kill -0 "${pids[0]}" 2>/dev/null || exit 1
  if "$CARGO_TARGET_DIR/debug/luxd" --healthcheck 2>/dev/null; then break; fi
  sleep 0.25
done
"$CARGO_TARGET_DIR/debug/luxd" --healthcheck
(cd web && exec node node_modules/vite/bin/vite.js --host 127.0.0.1 --port 15173 --strictPort) &
pids+=("$!")
wait -n
