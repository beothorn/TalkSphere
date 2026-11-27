# Discovery journal

One durable entry per Services operation key:

- **Prepared** with the effect and a 32-byte commit token;
- **Committed** with the effect and its decision time (zero for a query);
- **Aborted**.

An effect is either an index batch (placement identifiers fixed at preparation, the exact records and the price) or a
query (its exact staged result). Entries are replaced atomically. When full, the oldest finished entry is evicted;
prepared entries never are, so a journal full of prepared work refuses new entries with Limit. An unreadable entry makes
opening fail with Storage.
