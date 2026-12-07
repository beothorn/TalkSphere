#!/usr/bin/env bash
# The PoC story with real node processes: Alice and Carol are reachable providers, Bob only connects outward.
#   1. Alice wants an object kept; Bob keeps it and earns Alice credits (AT-E02).
#   2. Bob stores an object sealed to his own key at Alice and at Carol, checks and renews it.
#   3. Bob backs up his identity and catalog, loses his device, and Alice goes offline (AT-E03).
#   4. A fresh Bob restores from the backup, retrieves and decrypts the object from Carol, and restores redundancy at Dave.
# Usage, from the repository root after `cargo build --locked`:
#   docs_technical/poc/story.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
# Every command is printed before it runs. Nodes run on 127.0.0.1 ports 7461 (Alice), 7462 (Carol) and 7463 (Dave).
set -euo pipefail
W="$1"; TS="$2"; cd "$W"
PIDS=()
trap 'kill "${PIDS[@]}" 2>/dev/null || true' EXIT
run() { echo "\$ $*" | sed "s#$TS#talksphere#g; s#$W/##g"; "$@" 2>&1 | sed "s#$W/##g"; }
quiet() { "$@" >/dev/null 2>&1; }
field() { tr -d '\n ' | sed -n "s/.*\"$1\":\"\([^\"]*\)\".*/\1/p"; }
ctl() { local node="$1"; shift; "$TS" node-ctl --node-root "$node" "$@"; }
start() { local node="$1" port="$2"; shift 2; "$TS" serve --node-root "$node" --listen "127.0.0.1:$port" "$@" >"$node.out" 2>"$node.log" & PIDS+=($!); sleep 1; }

echo "== Initialize Alice, Bob, Carol and Dave"
echo '{"version":1,"credits":{"issuance":100000}}' > alice.json
quiet "$TS" node-init --node-root alice --config alice.json
quiet "$TS" node-init --node-root bob
quiet "$TS" node-init --node-root carol
quiet "$TS" node-init --node-root dave
A=$(cat alice/public-id); B=$(cat bob/public-id); C=$(cat carol/public-id); D=$(cat dave/public-id)
echo "Alice $A"; echo "Bob   $B"; echo "Carol $C"; echo "Dave  $D"
# Alice pays 200 of her credits for each object a contributor keeps for her.
echo '{"version":1,"credit":{"wanted":{"creditsPerObject":200,"maximumObjectBytes":1024,"retentionSeconds":300}}}' > alice/policy.json

echo; echo "== Start Alice and Carol; Bob connects out to both"
start alice 7461
start carol 7462
"$TS" serve --node-root bob --contact "$A?address=127.0.0.1&port=7461" --contact "$C?address=127.0.0.1&port=7462" >bob.out 2>bob.log & PIDS+=($!); sleep 2

echo; echo "== 1. Bob earns Alice's credits by keeping her wanted object (AT-E02)"
printf 'kept by bob for alice' > contribution
run ctl alice wanted-add --file contribution
quiet ctl bob trust --peer "$A" --millionths 1
run ctl bob fulfil --contact "$A"
run ctl bob balance --peer "$A"

echo; echo "== 2. Bob stores a sealed object at Alice and Carol, checks and renews it"
quiet ctl carol grant --peer "$B" --amount 100000
quiet ctl carol trust --peer "$B" --millionths 1
quiet ctl bob own --peer "$C" --amount 100000
quiet ctl bob trust --peer "$C" --millionths 1
quiet ctl alice grant --peer "$B" --amount 20000
quiet ctl alice trust --peer "$B" --millionths 1
quiet ctl bob own --peer "$A" --amount 20200
printf "Bob's private notes: the PoC recovery object." > original
for P in "$A?address=127.0.0.1&port=7461" "$C?address=127.0.0.1&port=7462"; do
  run ctl bob fetch --contact "$P" | head -c 200; echo " ..."
  OUT=$(ctl bob store --contact "$P" --file original --retention-seconds 60 --max-spend 20000 --encrypt)
  echo "$OUT"
  LEASE=$(echo "$OUT" | field leaseId)
done
CAROL_LEASE="$LEASE"
run ctl bob check --lease "$CAROL_LEASE" --provider "$C" --max-spend 1000 --offset 0 --expected-byte 01
run ctl bob renew --lease "$CAROL_LEASE" --provider "$C" --seconds 60 --max-spend 20000

echo; echo "== 3. Back up Bob, lose his device, and take Alice offline (AT-E03)"
kill "${PIDS[2]}"; wait "${PIDS[2]}" 2>/dev/null || true
run "$TS" node-backup --node-root bob --output bob-backup
rm -r bob
kill "${PIDS[0]}"; wait "${PIDS[0]}" 2>/dev/null || true
echo "Alice is offline; Bob's root is gone."

echo; echo "== 4. Restore Bob on a fresh root and recover from Carol alone"
run "$TS" node-restore --backup bob-backup --node-root bob-new
"$TS" serve --node-root bob-new --contact "$C?address=127.0.0.1&port=7462" >bob-new.out 2>bob-new.log & PIDS+=($!); sleep 2
run ctl bob-new retrieve --lease "$CAROL_LEASE" --provider "$C" --max-spend 20000 --output recovered
echo "recovered: $(cat recovered)"
cmp original recovered && echo "the recovered bytes equal the original"

echo; echo "== Restore redundancy at Dave"
start dave 7463
quiet ctl dave grant --peer "$B" --amount 100000
quiet ctl dave trust --peer "$B" --millionths 1
quiet ctl bob-new own --peer "$D" --amount 100000
quiet ctl bob-new trust --peer "$D" --millionths 1
run ctl bob-new fetch --contact "$D?address=127.0.0.1&port=7463" | head -c 200; echo " ..."
run ctl bob-new store --contact "$D?address=127.0.0.1&port=7463" --file recovered --retention-seconds 60 --max-spend 20000 --encrypt
echo "leases now at: $(ctl bob-new leases | grep -o '"provider": *"[^"]*"' | sort -u | tr '\n' ' ')"
echo; echo "== The plaintext appears in no log"
if grep -l "PoC recovery object" ./*.log ./*.out 2>/dev/null; then echo "FOUND (unexpected)"; exit 1; else echo "no log holds it"; fi
