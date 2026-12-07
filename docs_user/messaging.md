# Messages

Send a private message to someone who may be offline. It is encrypted for the recipient and signed by you, waits on a
server, and the recipient picks it up. The server cannot read it.

Continue from [Getting started](getting-started.md).

## 1. Get the recipient's credential

Bob prints his *credential* (his ID and public encryption key) and gives it to Alice, by email, chat or any other way.

```bash
bob credential > ~/ts/bob.credential
```

## 2. Send

```bash
echo "Lunch at noon?" > ~/ts/note.txt
alice message-send --to "$BOB" --credential ~/ts/bob.credential --file ~/ts/note.txt \
  --via "$SERVER" --retention-seconds 3600 --max-spend 1000
```

`--via` takes several servers separated by commas. The same message goes to each, so one server can disappear.

## 3. Receive

```bash
bob message-inbox --via "$SERVER" --max-spend 100
MESSAGE=$(bob messages | field messageId)
bob message-read --message "$MESSAGE" --output ~/ts/note.received --max-spend 1000
cat ~/ts/note.received
```

A message you already read is never paid for again.

## Manage what you sent

`message-status` says whether the recipient picked it up (`pending` or `recovered`).

```bash
alice messages
PLACEMENT=$(alice messages | field placementId)
alice message-status --placement "$PLACEMENT" --provider "$SERVER" --max-spend 100
alice message-renew --placement "$PLACEMENT" --provider "$SERVER" --seconds 3600 --max-spend 1000
```

## Take back a message

A message nobody picked up yet can be removed early. A server that gives back part of the price
(`credit.releasePercent` in its `policy.json`) returns it as credits.

```bash
echo "never mind" > ~/ts/oops.txt
SENT=$(alice message-send --to "$BOB" --credential ~/ts/bob.credential --file ~/ts/oops.txt \
  --via "$SERVER" --retention-seconds 3600 --max-spend 1000 | field placementId)
alice message-remove --placement "$SENT" --provider "$SERVER" --max-spend 100
```
