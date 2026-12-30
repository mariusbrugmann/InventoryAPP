#!/usr/bin/env bash
# Fails when UI and logic leak into each other.
set -uo pipefail
cd "$(dirname "$0")/.."
bad=0
report() { if [ -n "$2" ]; then echo "$1"; echo "$2"; bad=1; fi; }
src=(ui/src ui/phone)
report "ui/ contains Rust:" "$(find ui -path ui/node_modules -prune -o \( -name '*.rs' -o -name Cargo.toml \) -print)"
report "ui/ contains SQL:" "$(grep -rnE '\b(SELECT .+ FROM|INSERT INTO|UPDATE .+ SET|CREATE TABLE)\b' "${src[@]}" 2>/dev/null)"
report "ui/ builds printer bytes:" "$(grep -rnE '\\x1[bBdD]|0x1[bBdD]\b|\^XA' "${src[@]}" 2>/dev/null)"
report "network or Tauri calls outside ui/src/ipc and ui/phone:" \
  "$(grep -rnE 'fetch\(|XMLHttpRequest|WebSocket|EventSource|@tauri-apps|__TAURI' ui/src --include='*.ts' --include='*.tsx' 2>/dev/null | grep -v '^ui/src/ipc/')"
report "a crate depends on ui/:" "$(grep -rnE '\.\./(\.\./)*ui/' crates --include='*.rs' --include=Cargo.toml | grep -v 'crates/app-api/tests/export_ts.rs')"
[ $bad = 0 ] && echo "boundary ok"
exit $bad
