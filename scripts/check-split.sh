#!/usr/bin/env bash
# The local check of the score split (docs/dev/score-split.md): one commit builds `comparegraph` and `scoregraph`, and the
# scoring side links no comparing code. No CI needed; run it before a tag. Exit 0 = all four steps hold.
#   scripts/check-split.sh            every step
#   scripts/check-split.sh --quick    the boundary and the generated page only (no tests, no clippy)
set -euo pipefail
cd "$(dirname "$0")/.."
PKGS=(comparegraph-core comparegraph-score scoregraph comparegraph)
quick=0; [ "${1:-}" = "--quick" ] && quick=1
step() { printf '\n== %s\n' "$*"; }

if [ "$quick" = 0 ]; then
  step "1/4 tests"
  for p in "${PKGS[@]}"; do
    out=$(cargo test -p "$p" 2>&1) || { printf '%s\n' "$out" | tail -40; echo "check-split: tests of $p failed"; exit 1; }
    printf '%s\n' "$out" | awk -v p="$p" '/^test result/ {s++; ok+=$4; bad+=$6} END {printf "%s: %d passed, %d failed, %d binaries\n", p, ok, bad, s; if (s == 0) exit 1}' \
      || { echo "check-split: $p ran no test binary; a check that ran nothing has not passed"; exit 1; }
  done
  step "2/4 clippy -D warnings"
  for p in "${PKGS[@]}"; do cargo clippy -q -p "$p" --tests -- -D warnings; echo "$p: clean"; done
fi

step "3/4 the boundary: the scoring side links no comparing code"
for p in comparegraph-score scoregraph; do
  tree=$(cargo tree -p "$p" -e normal --prefix none | sort -u)
  [ -n "$tree" ] || { echo "check-split: cargo tree -p $p printed nothing"; exit 1; }
  bad=$(printf '%s\n' "$tree" | grep -E '^(tree-sitter|comparegraph v)' || true)
  if [ -n "$bad" ]; then echo "check-split: $p links comparing code:"; printf '%s\n' "$bad"; exit 1; fi
  echo "$p: $(printf '%s\n' "$tree" | wc -l | tr -d ' ') crates, no tree-sitter grammar, no comparegraph package"
done

step "4/4 the generated command page is current"
want=$(cargo run -q -p scoregraph -- commands --markdown | tr -d '\r')
[ -n "$want" ] || { echo "check-split: scoregraph commands --markdown printed nothing"; exit 1; }
if [ "$want" != "$(tr -d '\r' < docs/scoregraph-commands.md)" ]; then
  echo "check-split: docs/scoregraph-commands.md is stale; run: cargo run -q -p scoregraph -- commands --markdown > docs/scoregraph-commands.md"; exit 1
fi
echo "docs/scoregraph-commands.md: current"
printf '\ncheck-split: ok\n'
