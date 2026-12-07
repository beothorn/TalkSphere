#!/usr/bin/env bash
# Runs the Public File Sharing walkthrough end to end and prints each command with its output.
# Usage, from the repository root after cargo build --locked:
#   docs_technical/files/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
# It starts an indexer and two hosts on 127.0.0.1:7351-7353 and one outbound-only client, and stops them on exit.
set -euo pipefail
W="$1"; TS="$2"; cd "$W"
run() { echo "\$ $*" | sed "s#$TS#talksphere#; s#$W/##g"; "$@" 2>&1 | sed "s#$W/##g"; echo; }
quiet() { "$@" >/dev/null 2>&1; }
fund() { # fund PROVIDER REQUESTER AMOUNT
  quiet $TS node-ctl --node-root "$1" grant --peer "$(cat "$2"/public-id)" --amount "$3"
  quiet $TS node-ctl --node-root "$1" trust --peer "$(cat "$2"/public-id)" --millionths 1
  quiet $TS node-ctl --node-root "$2" own --peer "$(cat "$1"/public-id)" --amount "$3"
  quiet $TS node-ctl --node-root "$2" trust --peer "$(cat "$1"/public-id)" --millionths 1
}
echo '{"version":1,"discovery":{}}' > indexer.json
echo '{"version":1,"files":{}}' > host.json
quiet $TS node-init --node-root ix --config indexer.json
quiet $TS node-init --node-root a --config host.json
quiet $TS node-init --node-root b --config host.json
quiet $TS node-init --node-root k
IX=$(cat ix/public-id); A=$(cat a/public-id)
$TS serve --node-root ix --listen 127.0.0.1:7351 > ix.out 2> ix.log & P1=$!
sleep 1
C="$IX?address=127.0.0.1&port=7351"
$TS serve --node-root a --listen 127.0.0.1:7352 --contact "$C" > a.out 2> a.log & P2=$!
$TS serve --node-root b --listen 127.0.0.1:7353 --contact "$C" > b.out 2> b.log & P3=$!
$TS serve --node-root k --contact "$C" > k.out 2> k.log & P4=$!
trap 'kill $P1 $P2 $P3 $P4 2>/dev/null || true' EXIT
sleep 2
fund ix a 100; fund ix b 100; fund ix k 100; fund a k 1000; fund b k 1000
mkdir -p share/docs
printf 'Hello from a shared tree.\n' > share/readme.txt
head -c 40000 /dev/zero | tr '\0' 'x' > share/docs/big.txt
run $TS node-ctl --node-root a files-share --path "$W/share"
SHARE=$($TS node-ctl --node-root a files | python3 -c 'import json,sys; print(json.load(sys.stdin)["hosted"][0]["share"])')
quiet $TS node-ctl --node-root b files-share --path "$W/share"
for h in a b; do
  quiet $TS node-ctl --node-root $h discovery-publish --via "$IX" --max-spend 10
  run $TS node-ctl --node-root $h files-publish --share "$SHARE" --via "$IX" --max-spend 10
done
run $TS node-ctl --node-root k files-catalog --via "$A?address=127.0.0.1&port=7352" --max-spend 5
run $TS node-ctl --node-root k files-download --share "$SHARE" --locate --indexers "$IX" --max-spend 5
run $TS node-ctl --node-root k files
run $TS node-ctl --node-root k files-download --share "$SHARE" --locate --indexers "$IX" --max-spend 400 --output "$W/downloaded"
run cat downloaded/readme.txt
run $TS node-ctl --node-root k balance --peer "$A"
