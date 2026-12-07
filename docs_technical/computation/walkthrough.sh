#!/usr/bin/env bash
# Runs the Computation walkthrough end to end and prints each command with its output.
# Usage, from the repository root after cargo build --locked:
#   docs_technical/computation/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
# It starts a provider on 127.0.0.1:7361 and two outbound-only clients, and stops them on exit.
set -euo pipefail
W="$1"; TS="$2"; cd "$W"
run() { echo "\$ $*" | sed "s#$TS#talksphere#; s#$W/##g"; "$@" 2>&1 | sed "s#$W/##g" || true; echo; }
quiet() { "$@" >/dev/null 2>&1; }
fund() { # fund PROVIDER REQUESTER AMOUNT
  quiet $TS node-ctl --node-root "$1" grant --peer "$(cat "$2"/public-id)" --amount "$3"
  quiet $TS node-ctl --node-root "$1" trust --peer "$(cat "$2"/public-id)" --millionths 1
  quiet $TS node-ctl --node-root "$2" own --peer "$(cat "$1"/public-id)" --amount "$3"
  quiet $TS node-ctl --node-root "$2" trust --peer "$(cat "$1"/public-id)" --millionths 1
}
echo '{"version":1,"computation":{}}' > provider.json
quiet $TS node-init --node-root p --config provider.json
quiet $TS node-init --node-root k
quiet $TS node-init --node-root u
P=$(cat p/public-id); U=$(cat u/public-id)
$TS serve --node-root p --listen 127.0.0.1:7361 > p.out 2> p.log & P1=$!
sleep 1
C="$P?address=127.0.0.1&port=7361"
$TS serve --node-root k --contact "$C" > k.out 2> k.log & P2=$!
$TS serve --node-root u --contact "$C" > u.out 2> u.log & P3=$!
trap 'kill $P1 $P2 $P3 2>/dev/null || true' EXIT
sleep 2
fund p k 100; fund p u 100
# The provider holds u's credits but does not trust it, so it never runs u's code.
quiet $TS node-ctl --node-root p trust --peer "$U" --millionths 0
cat > fib.js <<'JS'
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
"fib(20) = " + fib(20)
JS
run $TS node-ctl --node-root k compute --via "$P" --file "$W/fib.js" --max-ms 5000 --max-spend 5
OP=$($TS node-ctl --node-root k compute --via "$P" --source '[3, 1, 2].sort().join(" < ")' --max-ms 1000 --max-spend 1 | python3 -c 'import json,sys; r=json.load(sys.stdin); print(r["operation"])')
run $TS node-ctl --node-root k compute --via "$P" --source 'JSON.parse("{not json")' --max-ms 1000 --max-spend 1
run $TS node-ctl --node-root k compute --via "$P" --source 'for (;;) {}' --max-ms 2000 --max-spend 2
run $TS node-ctl --node-root k compute --via "$P" --source '1' --max-ms 10000 --max-spend 5
run $TS node-ctl --node-root k compute-check --operation "$OP" --deterministic
run $TS node-ctl --node-root u compute --via "$P" --source '1' --max-ms 1000 --max-spend 1
run $TS node-ctl --node-root k balance --peer "$P"
