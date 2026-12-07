# Credits and trust

There is no global money. Each provider issues its **own** credits, and they only mean something at that provider (or at
someone who agrees to accept them). Each node keeps its own books:

| Command | Who runs it | Meaning |
| --- | --- | --- |
| `grant --peer ID --amount N` | provider | "I issue N of my credits to you." |
| `own --peer ID --amount N` | user | "I hold N credits from that provider." Sets the total, it does not add. |
| `trust --peer ID --millionths N` | both | How much you trust a peer, from 0 to 1000000. |
| `balance --peer ID` | both | What you own from them, what you issued to them, and your trust. |

Nobody can change your books remotely. That is why a grant is recorded on both sides.

Continue from [Getting started](getting-started.md).

## See your balance

```bash
alice balance --peer "$SERVER"
server balance --peer "$ALICE"
```

## Limit what you pay

Every paid command needs `--max-spend`. If the price is higher, nothing is bought and nothing is charged.

If the connection is lost after a request was sent, TalkSphere reports `unknown_outcome` and does **not** retry, so you
are never charged twice behind your back. List those cases with:

```bash
alice outcomes --unknown
```

## Pay one provider with another's credits

A shop can accept the credits of someone else, here the server from the setup. The shop's price is paid by moving your
server credits to the shop; the server may charge a transfer fee.

```bash
cat > ~/ts/shop.json <<'JSON'
{"version":1,"credits":{"thirdParty":true}}
JSON
SHOP=$(talksphere node-init --node-root ~/ts/shop --config ~/ts/shop.json)
# Say whose credits the shop takes, in the offering that node-init wrote.
sed -i "s/\"creditIssuer\": null/\"creditIssuer\": \"$SERVER\"/" ~/ts/shop/node.json
SHOP_AT="$SHOP?address=127.0.0.1&port=7002"
talksphere serve --node-root ~/ts/shop --listen 127.0.0.1:7002 --contact "$SERVER_AT" > ~/ts/shop.log 2>&1 &
SHOP_PID=$!
sleep 2
# The shop trusts the issuer and the customer, and the customer trusts the shop.
talksphere node-ctl --node-root ~/ts/shop trust --peer "$SERVER" --millionths 1
talksphere node-ctl --node-root ~/ts/shop trust --peer "$ALICE" --millionths 1
alice trust --peer "$SHOP" --millionths 1

echo "bought with server credits" > ~/ts/parcel.txt
alice fetch --contact "$SHOP_AT" > /dev/null
alice store --contact "$SHOP_AT" --issuer "$SERVER_AT" --file ~/ts/parcel.txt \
  --retention-seconds 60 --max-spend 20000
```

The reply shows `transferFee` and `settlementState`; `settled` means the shop has been paid.

```bash
kill $SHOP_PID
```
