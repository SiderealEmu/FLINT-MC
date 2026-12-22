#!/bin/bash
# Compare Flint with vanilla on parity scenarios.
# usage: tools/parity/run.sh VANILLA_WORLD_DIR [scenario.txt ...]   (vanilla server running)
# With PARITY_EXPERIMENT=redstone_experiments both sides play that experiment; the vanilla
# world has to be made with it (vanilla_server.sh reads the same variable).
set -e
world=$1; shift
out=${PARITY_OUT:-/tmp/parity}
mkdir -p "$out"
[ $# -gt 0 ] || set -- tools/parity/scenarios/*.txt
cargo test --release --no-run -q 2>/dev/null
fail=0
for s in "$@"; do
  n=$(basename "$s" .txt)
  python3 tools/parity/vanilla_run.py "$world" "$s" "$out/$n.vanilla.txt"
  FLINT_PARITY_SCENARIO="$s" FLINT_PARITY_OUT="$out/$n.flint.txt" cargo test --release -q parity_scenario -- --ignored >/dev/null 2>&1
  if diff <(sort "$out/$n.vanilla.txt") <(sort "$out/$n.flint.txt") > "$out/$n.diff"; then
    echo "$n: identical ($(wc -l < "$out/$n.vanilla.txt") lines)"
  else
    echo "$n: $(grep -c '^[<>]' "$out/$n.diff") differing lines (see $out/$n.diff)"; fail=1
  fi
done
exit $fail
