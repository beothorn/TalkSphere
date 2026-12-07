# Backup and restore

A backup lets a new device take over your identity and get your stored files back.

It contains your keys, your list of leases, your credit and trust figures and your `node.json`. It does **not** contain
the stored files themselves, your messages or other data.

**The backup is not encrypted. Anyone who has it can act as you.** Keep it somewhere safe.

Continue from [Getting started](getting-started.md).

## Back up

First store something, so there is something to recover. Then stop the node: a running node cannot be backed up.

```bash
echo "do not lose this" > ~/ts/keep.txt
alice fetch --contact "$SERVER_AT" > /dev/null
alice store --contact "$SERVER_AT" --file ~/ts/keep.txt --retention-seconds 600 --max-spend 100000 --encrypt
LEASE=$(alice leases | field leaseId)

kill $ALICE_PID; sleep 1
talksphere node-backup --node-root ~/ts/alice --output ~/ts/alice-backup
```

## Restore

Here we pretend the device was lost by moving the node away.

```bash
mv ~/ts/alice ~/ts/alice-lost
talksphere node-restore --backup ~/ts/alice-backup --node-root ~/ts/alice
talksphere serve --node-root ~/ts/alice --contact "$SERVER_AT" > ~/ts/alice.log 2>&1 &
ALICE_PID=$!
sleep 2
alice retrieve --lease "$LEASE" --max-spend 100000 --output ~/ts/keep.back
cat ~/ts/keep.back
```

Never run the old and the restored node at the same time.
