# Durable client catalog

`Durable<T>` is a bounded list of entries kept in one owner-only JSON file,
`{"version":1,"owner":ID,"entries":[...]}`, scoped to the local identity.

- `open(path, owner, maximum, maximum_file_bytes, encode, decode)`: opens the list,
  empty when the file is absent. A file for another owner, an oversized or malformed
  file, more than `maximum` entries, or an entry `decode` refuses fails as `Corrupt`; the
  file is never rewritten, so damage stays inspectable.
- `list()`: every entry in order.
- `update(change)`: applies `change` to a copy, then writes the copy to a private
  temporary file, syncs it and renames it over the old file; memory changes only after
  that succeeded. Fails `Full` (entry or file bound), `Write` (nothing changed) or with
  the error `change` returned.
