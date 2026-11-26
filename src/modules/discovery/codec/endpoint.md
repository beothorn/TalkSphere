# Discovery endpoints

An endpoint is one place to try a TCP connection: an address and a port in `1 .. 65535`.

Address kinds: `0x00` IPv4 (4 bytes), `0x01` IPv6 (16 bytes), `0x02` DNS name. A DNS name is 1 to 253 bytes of
dot-separated labels; each label is 1 to 63 bytes of lowercase letters, digits and hyphens and does not start or end
with a hyphen. A trailing dot is invalid.

Canonical bytes: `u8(kind) || u16be(address length) || address || u16be(port)`.

- `Endpoint.new(address, port)` validates; `Endpoint.fromSocket(ip:port)` builds an IP endpoint.
- `endpoint.canonical()` returns the canonical bytes; `endpoint.socket()` returns the IP socket address, or nothing for a
  DNS name, whose resolution is a local concern.
- `Endpoint.decodePrefix(bytes)` reads one endpoint from the start of `bytes` and reports how many bytes it used. It
  fails for truncation, unknown kinds, wrong IP lengths, invalid names and port zero.
- `canonicalSet(endpoints)` returns their canonical bytes sorted in ascending unsigned order; it fails for an empty set,
  duplicates or more than 65535 endpoints.

An endpoint never proves identity: the peer must authenticate after connecting.
