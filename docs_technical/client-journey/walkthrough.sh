#!/usr/bin/env bash
# Runs the client journey walkthrough end to end and prints each command with its output.
# Usage, from the repository root after cargo build --locked:
#   docs_technical/client-journey/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
# It starts one server and two clients on 127.0.0.1:7151 and stops them on exit.
set -euo pipefail
W="$1"; TS="$2"; cd "$W"
run() { echo "\$ $*" | sed "s#$TS#talksphere#; s#$W/##g"; "$@" 2>&1 | sed "s#$W/##g"; echo; }
quiet() { "$@" >/dev/null 2>&1; }
echo '{"version":1,"messaging":{},"hostedPublications":{}}' > server.json
cat > policy.json <<'P'
{"version":1,"credit":{"releasePercent":50,"wanted":{"creditsPerObject":200,"maximumObjectBytes":4096,"retentionSeconds":3600}},
 "redundancy":{"target":1,"checkSeconds":600,"renewBeforeSeconds":600,"maxSpend":1000,"retrySeconds":5},
 "trust":{"contribution":200000,"ceiling":600000}}
P
run $TS node-init --node-root s1 --config server.json
S1=$(cat s1/public-id); cp policy.json s1/policy.json
run $TS node-init --node-root alice
run $TS node-init --node-root bob
A=$(cat alice/public-id); B=$(cat bob/public-id)
$TS serve --node-root s1 --listen 127.0.0.1:7151 > s1.out 2> s1.log & P1=$!
sleep 1
C1="$S1?address=127.0.0.1&port=7151"
$TS serve --node-root alice --listen 127.0.0.1:0 --contact "$C1" > alice.out 2> alice.log & P2=$!
$TS serve --node-root bob --listen 127.0.0.1:0 --contact "$C1" > bob.out 2> bob.log & P3=$!
trap 'kill $P1 $P2 $P3 2>/dev/null || true' EXIT
sleep 2
echo "s1 printed: $(head -1 s1.out)"; echo
for who in alice bob; do
  quiet $TS node-ctl --node-root $who trust --peer "$S1" --millionths 1
  printf 'object for %s' $who > obj-$who
  run $TS node-ctl --node-root s1 wanted-add --file obj-$who
  run $TS node-ctl --node-root $who fulfil --contact "$S1"
done
$TS node-ctl --node-root bob credential > bob.credential
run cat bob.credential
printf 'Lunch at noon?' > note.txt
run $TS node-ctl --node-root alice message-send --to "$B" --credential bob.credential --file note.txt --via "$S1" --retention-seconds 3600 --max-spend 100
run $TS node-ctl --node-root bob message-inbox --via "$S1" --max-spend 10
M=$($TS node-ctl --node-root bob messages | python3 -c 'import json,sys; print([p for p in json.load(sys.stdin)["placements"] if p["role"]=="discovered"][0]["messageId"])')
run $TS node-ctl --node-root bob message-read --message "$M" --output note.read --max-spend 100
run cat note.read
mkdir -p site && printf '<h1>Alice</h1>' > site/index.html
run $TS node-ctl --node-root alice page-publish --dir site --via "$S1" --retention-seconds 3600 --max-spend 100
run $TS node-ctl --node-root bob page-get --publisher "$A" --via "$S1" --output alice-page --max-spend 100
run cat alice-page/index.html
run $TS node-ctl --node-root alice feed-post --body 'First post from a phone' --via "$S1" --retention-seconds 3600 --max-spend 100
run $TS node-ctl --node-root bob feed-follow --publisher "$A" --hosts "$S1"
run $TS node-ctl --node-root bob feed-read --max-spend 100
sleep 6
run $TS node-ctl --node-root s1 replicas
run $TS node-ctl --node-root alice balance --peer "$S1"
