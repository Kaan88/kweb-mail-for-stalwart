#!/usr/bin/env bash
# Dev-only: download pinned jCardSim + SmartPGP sources into ~/tools/cardsim,
# build them and CardServer. Nothing here is part of the app.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="${CARDSIM_HOME:-$HOME/tools/cardsim}"
JDK="${JDK_BIN:-/c/Users/kaank/tools/jdk/jdk-21.0.13+9/bin}"
DL="$ROOT/dl"
mkdir -p "$DL"

JCARDSIM_COMMIT=caa8af2dc195f047fb4fc20efcfc0cbc12fd4be9   # licel/jcardsim master, 3.0.5-SNAPSHOT
SMARTPGP_COMMIT=1e861d6429dd33f64cef7acdeba3b6447bcfde4d   # github-af/SmartPGP branch javacard-3.0.4 (master needs JC 3.1 XEC APIs jCardSim lacks)
SDKS_COMMIT=b8a59c0e76454a0c8542dc49cd8b442fa6fd100c       # martinpaljak/oracle_javacard_sdks
M=https://repo1.maven.org/maven2
GH=https://github.com

# name|url|sha256
FILES="
jcardsim.zip|$GH/licel/jcardsim/archive/$JCARDSIM_COMMIT.zip|18533475396e7e594e637e942206c1f9c73f1b9433f4edaa28e4f9d86a701213
smartpgp.zip|$GH/github-af/SmartPGP/archive/$SMARTPGP_COMMIT.zip|b302c99fd7245a6e8bed5e4eafc06b25e5ff5162a2e39faae74f369d9eac452a
api_classic.jar|https://raw.githubusercontent.com/martinpaljak/oracle_javacard_sdks/$SDKS_COMMIT/jc305u3_kit/lib/api_classic.jar|686c789a2a7a0176366b45dbe1971c02b4d24f8a185ae0aee7c67fedfaed4bc0
bcprov-jdk14-1.84.jar|$M/org/bouncycastle/bcprov-jdk14/1.84/bcprov-jdk14-1.84.jar|9193796612c56e50a50646808f21d0274a2bb98f100f8ebb33606a51b6bf4e8d
kryo-5.6.2.jar|$M/com/esotericsoftware/kryo/5.6.2/kryo-5.6.2.jar|4e8b1d2f4977187af8a51a957329722dc1cdc56a7c94fbb5a791e82897629cff
reflectasm-1.11.9.jar|$M/com/esotericsoftware/reflectasm/1.11.9/reflectasm-1.11.9.jar|712b44da79a5b7f47a28cbfcb3d8ecfc872fae349c48aa4d3e38a5d69956afce
objenesis-3.4.jar|$M/org/objenesis/objenesis/3.4/objenesis-3.4.jar|95488102feaf2e2858adf6b299353677dac6c15294006f8ed1c5556f8e3cd251
minlog-1.3.1.jar|$M/com/esotericsoftware/minlog/1.3.1/minlog-1.3.1.jar|5d4d632cfbebfe0a7644501cc303570b691406181bee65e9916b921c767d7c72
asm-7.2.jar|$M/org/ow2/asm/asm/7.2/asm-7.2.jar|7e6cc9e92eb94d04e39356c6d8144ca058cda961c344a7f62166a405f3206672
asm-commons-7.2.jar|$M/org/ow2/asm/asm-commons/7.2/asm-commons-7.2.jar|0e86b8b179c5fb223d1a880a0ff4960b6978223984b94e62e71135f2d8ea3558
asm-tree-7.2.jar|$M/org/ow2/asm/asm-tree/7.2/asm-tree-7.2.jar|c063f5a67fa03cdc9bd79fd1c2ea6816cc4a19473ecdfbd9e9153b408c6f2656
asm-util-7.2.jar|$M/org/ow2/asm/asm-util/7.2/asm-util-7.2.jar|6e24913b021ffacfe8e7e053d6e0ccc731941148cfa078d4f1ed3d96904530f8
asm-analysis-7.2.jar|$M/org/ow2/asm/asm-analysis/7.2/asm-analysis-7.2.jar|be922aae60ff1ff1768e8e6544a38a7f92bd0a6d6b0b9791f94955d1bd453de2
"

for line in $FILES; do
  IFS='|' read -r name url sha <<<"$line"
  f="$DL/$name"
  [ -f "$f" ] || curl -sfL -o "$f" "$url"
  got=$(sha256sum "$f" | cut -d' ' -f1)
  if [ "$got" != "$sha" ]; then echo "SHA-256 mismatch for $name: $got" >&2; exit 1; fi
done

cd "$ROOT"
rm -rf src && mkdir src && cd src
unzip -q "$DL/jcardsim.zip"
unzip -q "$DL/smartpgp.zip"
JCS_SRC="$ROOT/src/jcardsim-$JCARDSIM_COMMIT"
PGP_SRC="$ROOT/src/SmartPGP-$SMARTPGP_COMMIT"
# SmartPGP's own patch: advertise extended length in the card capabilities.
(cd "$PGP_SRC" && patch -p1 -s < patches/support_extended_length.patch)
if [ -f "$HERE/smartpgp.patch" ]; then (cd "$PGP_SRC" && patch -p1 -s < "$HERE/smartpgp.patch"); fi

# Java on Windows wants C:/... paths
win() { cygpath -m "$1" 2>/dev/null || echo "$1"; }
DEPS=""
for j in api_classic bcprov-jdk14-1.84 kryo-5.6.2 objenesis-3.4 minlog-1.3.1 reflectasm-1.11.9 asm-7.2 asm-commons-7.2 asm-tree-7.2 asm-util-7.2 asm-analysis-7.2; do
  DEPS="$DEPS;$(win "$DL/$j.jar")"
done
DEPS="${DEPS#;}"

# 1. jCardSim: compile, add the Java Card API classes, let its processor patch them (as its pom does).
OUT="$ROOT/build"; rm -rf "$OUT"; mkdir -p "$OUT/jcardsim" "$OUT/smartpgp" "$OUT/server"
WOUT="$(win "$OUT")"
find "$JCS_SRC/src/main/java" -name '*.java' | while read -r f; do win "$f"; done > "$ROOT/jcs-srcs.txt"
"$JDK/javac" -nowarn -encoding UTF-8 --release 11 -cp "$DEPS" -d "$WOUT/jcardsim" @"$(win "$ROOT/jcs-srcs.txt")" 2>&1 | grep -v '^Note:' || true
(cd "$OUT/jcardsim" && "$JDK/jar" xf "$(win "$DL/api_classic.jar")" javacard javacardx)
"$JDK/java" -cp "$WOUT/jcardsim;$DEPS" com.licel.jcardsim.utils.JavaCardApiProcessor "$WOUT/jcardsim" > "$ROOT/api-processor.log"
if [ -d "$JCS_SRC/src/main/resources" ]; then cp -r "$JCS_SRC/src/main/resources/." "$OUT/jcardsim/"; fi

RUNCP="$WOUT/jcardsim;$DEPS"
# 2. SmartPGP applet
find "$PGP_SRC/src" -name '*.java' | while read -r f; do win "$f"; done > "$ROOT/pgp-srcs.txt"
"$JDK/javac" -nowarn -encoding UTF-8 --release 11 -cp "$RUNCP" -d "$WOUT/smartpgp" @"$(win "$ROOT/pgp-srcs.txt")"
# 3. CardServer
"$JDK/javac" -encoding UTF-8 --release 11 -cp "$WOUT/smartpgp;$RUNCP" -d "$WOUT/server" "$(win "$HERE/CardServer.java")"
echo "built into $OUT; start with dev/cardsim/run.sh [port]"
