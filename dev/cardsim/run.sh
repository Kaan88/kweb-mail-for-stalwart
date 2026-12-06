#!/usr/bin/env bash
# Start the OpenPGP card simulator (build it first with dev/cardsim/setup.sh).
set -euo pipefail
ROOT="${CARDSIM_HOME:-$HOME/tools/cardsim}"
JDK="${JDK_BIN:-/c/Users/kaank/tools/jdk/jdk-21.0.13+9/bin}"
win() { cygpath -m "$1" 2>/dev/null || echo "$1"; }
CP="$(win "$ROOT/build/server");$(win "$ROOT/build/smartpgp");$(win "$ROOT/build/jcardsim")"
for j in "$ROOT"/dl/*.jar; do CP="$CP;$(win "$j")"; done
exec "$JDK/java" -cp "$CP" CardServer "${1:-35963}"
