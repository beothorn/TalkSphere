#!/usr/bin/env bash
# Runs the Discovery walkthrough end to end and prints each command with its output.
# Usage, from the repository root after cargo build --locked:
#   docs_technical/discovery/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
# It starts three indexing servers on 127.0.0.1:7251-7253 and one outbound-only client, and stops them on exit.
set -euo pipefail
W="$1"; TS="$2"; cd "$W"
run() { echo "\$ $*" | sed "s#$TS#talksphere#; s#$W/##g"; "$@" 2>&1 | sed "s#$W/##g"; echo; }
quiet() { "$@" >/dev/null 2>&1; }
fund() { # fund PROVIDER REQUESTER: credits and trust at the provider, mirrored by the requester
  quiet $TS node-ctl --node-root "$1" grant --peer "$(cat "$2"/public-id)" --amount 100
  quiet $TS node-ctl --node-root "$1" trust --peer "$(cat "$2"/public-id)" --millionths 1
  quiet $TS node-ctl --node-root "$2" own --peer "$(cat "$1"/public-id)" --amount 100
  quiet $TS node-ctl --node-root "$2" trust --peer "$(cat "$1"/public-id)" --millionths 1
}
echo '{"version":1,"discovery":{}}' > indexer.json
for n in a b c; do run $TS node-init --node-root $n --config indexer.json; done
run $TS node-init --node-root k
A=$(cat a/public-id); B=$(cat b/public-id); C=$(cat c/public-id)
$TS serve --node-root a --listen 127.0.0.1:7251 > a.out 2> a.log & P1=$!
sleep 1
$TS serve --node-root b --listen 127.0.0.1:7252 --contact "$A?address=127.0.0.1&port=7251" > b.out 2> b.log & P2=$!
sleep 1
$TS serve --node-root c --listen 127.0.0.1:7253 --contact "$B?address=127.0.0.1&port=7252" > c.out 2> c.log & P3=$!
$TS serve --node-root k --contact "$A?address=127.0.0.1&port=7251" > k.out 2> k.log & P4=$!
trap 'kill $P1 $P2 $P3 $P4 2>/dev/null || true' EXIT
sleep 2
fund a b; fund b c; fund a k; fund b k
run $TS node-ctl --node-root b discovery-publish --via "$A" --max-spend 10
run $TS node-ctl --node-root c discovery-publish --via "$B" --max-spend 10
quiet $TS node-ctl --node-root a fetch --contact "$B"
run $TS node-ctl --node-root k discovery-resolve --identity "$B" --via "$A" --max-spend 5
run $TS node-ctl --node-root k discovery-lookup --identity "$C" --via "$A" --max-spend 10
run $TS node-ctl --node-root k fetch --contact "$C?address=127.0.0.1&port=7253"
P=$($TS node-ctl --node-root b discovery | python3 -c 'import json,sys; print(json.load(sys.stdin)["placements"][0]["indexId"])')
run $TS node-ctl --node-root b discovery-check --placement "$P" --via "$A"
run $TS node-ctl --node-root k discovery-identities --via "$A" --max-spend 2
run $TS node-ctl --node-root k discovery
run $TS node-ctl --node-root k balance --peer "$A"
