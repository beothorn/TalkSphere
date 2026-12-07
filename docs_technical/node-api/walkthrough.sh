#!/usr/bin/env bash
# Runs the Node API walkthrough end to end and prints the client's input and every line it receives.
# Usage, from the repository root after cargo build --locked --examples:
#   docs_technical/node-api/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere" "$PWD/target/debug/examples/node_api_client"
# It starts a provider on 127.0.0.1:7371 and a client node whose Node API listens on 127.0.0.1:7372, and stops them on exit.
set -euo pipefail
W="$1"; TS="$2"; CLIENT="$3"; cd "$W"
show() { sed "s#$TS#talksphere#; s#$CLIENT#node_api_client#; s#$W/##g"; }
run() { echo "\$ $*" | show; "$@" 2>&1 | show || true; echo; }
quiet() { "$@" >/dev/null 2>&1; }
echo '{"version":1,"computation":{}}' > provider.json
echo '{"version":1,"nodeApi":{"listen":"127.0.0.1:7372","clients":{"ui":{"spending":10,"perRequest":5}}}}' > client.json
quiet $TS node-init --node-root p --config provider.json
quiet $TS node-init --node-root k --config client.json
P=$(cat p/public-id); K=$(cat k/public-id)
run $TS node-api-token --node-root "$W/k" --client ui --create "$W/ui.token"
$TS serve --node-root p --listen 127.0.0.1:7371 > p.out 2> p.log & P1=$!
sleep 1
$TS serve --node-root k --contact "$P?address=127.0.0.1&port=7371" > k.out 2> k.log & P2=$!
trap 'kill $P1 $P2 2>/dev/null || true' EXIT
sleep 2
quiet $TS node-ctl --node-root p grant --peer "$K" --amount 100
quiet $TS node-ctl --node-root p trust --peer "$K" --millionths 1
quiet $TS node-ctl --node-root k own --peer "$P" --amount 100
quiet $TS node-ctl --node-root k trust --peer "$P" --millionths 1
printf 'Text the application wants evaluated.\n' > note.txt
cat > requests.txt <<JSON
{"id":"open","operation":"connection.open","address":"127.0.0.1","port":7371,"expected_peer_id":"$P"}
@save C result.connection_id
{"id":"def","operation":"service.get","connection_id":"{{C}}","offering_id":"computation-standard"}
{"id":"run","operation":"service.invoke","connection_id":"{{C}}","offering_id":"computation-standard","service":"cr2se.computation","service_version":1,"credit_issuer":"$P","maximum_price":"2","arguments":{"language":"javascript","languageVersion":"ECMAScript 2024","source":"[3, 1, 2].sort().join(' < ')","maxExecutionMilliseconds":"2000"}}
{"id":"big","operation":"service.invoke","connection_id":"{{C}}","offering_id":"computation-standard","service":"cr2se.computation","service_version":1,"credit_issuer":"$P","maximum_price":"1","arguments":{"language":"javascript","languageVersion":"ECMAScript 2024","source":"'0123456789'.repeat(500)","maxExecutionMilliseconds":"1000"}}
@save B result.service_result.result.\$textBlob
@get {{B}} result.txt
{"id":"cap","operation":"service.invoke","connection_id":"{{C}}","offering_id":"computation-standard","service":"cr2se.computation","service_version":1,"credit_issuer":"$P","maximum_price":"6","arguments":{"language":"javascript","languageVersion":"ECMAScript 2024","source":"1","maxExecutionMilliseconds":"1000"}}
{"id":"balance","operation":"ledger.balance","connection_id":"{{C}}"}
JSON
sed "s#$P#PROVIDER#g" requests.txt > shown.txt
echo '$ cat requests.txt'; cat shown.txt; echo
echo '$ node_api_client 127.0.0.1:7372 ui.token < requests.txt'
"$CLIENT" 127.0.0.1:7372 "$W/ui.token" < requests.txt 2>&1 | show | sed "s#$P#PROVIDER#g" | python3 -c '
import json, sys
for line in sys.stdin:
    try:
        value = json.loads(line)
    except ValueError:
        print(line, end=""); continue
    # The definition is long; show only its identity.
    if value.get("id") == "def":
        d = value["result"]["service_definition"]
        value["result"]["service_definition"] = {"id": d["id"], "service": d["service"], "serviceVersion": d["serviceVersion"], "...": "input, output and check schemas"}
    print(json.dumps(value))'
echo
run wc -c result.txt
echo '$ node_api_client 127.0.0.1:7372 wrong.token < /dev/null'
printf 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\n' > wrong.token
"$CLIENT" 127.0.0.1:7372 "$W/wrong.token" < /dev/null 2>&1 | show || true
