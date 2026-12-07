# Storage

Keep a file on a provider's node for a chosen time. The result is a **lease**: your receipt, with an ID and an expiry.
Files are up to 16384 bytes each; for larger public files use [File sharing](files.md).

Use `--encrypt` for anything private. The file is sealed to your own key before it leaves, so the provider only holds
unreadable bytes.

## Price

With the default terms, storing costs about *size in bytes × seconds ÷ 2* credits. A 165-byte encrypted note kept for
10 minutes costs about 50000. Providers set their own prices.

Continue from [Getting started](getting-started.md).

## Store a file

```bash
echo "my private notes" > ~/ts/notes.txt
alice fetch --contact "$SERVER_AT" > /dev/null   # read the server's offer first
alice store --contact "$SERVER_AT" --file ~/ts/notes.txt \
  --retention-seconds 600 --max-spend 100000 --encrypt
```

## List your leases

```bash
alice leases
LEASE=$(alice leases | field leaseId)
```

## Get it back

```bash
alice retrieve --lease "$LEASE" --max-spend 100000 --output ~/ts/notes.back
cat ~/ts/notes.back
```

The bytes are verified, and decrypted if you stored them with `--encrypt`. `--output` never overwrites a file.

## Check that the provider still has it

A paid check asks for one byte and compares it with what you expect. An encrypted file always begins with the byte `01`.

```bash
alice check --lease "$LEASE" --offset 0 --expected-byte 01 --max-spend 1000
```

For a file stored without `--encrypt`, use `--expected-file` with your original copy.

## Keep it longer, or remove it

```bash
alice renew --lease "$LEASE" --seconds 600 --max-spend 100000
alice remove --lease "$LEASE" --max-spend 1000
```

To survive losing your device, make a [backup](backup.md). To survive a provider disappearing, store the file at two.
