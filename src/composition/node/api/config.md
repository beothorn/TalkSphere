# Node API configuration

`parse(value)` reads the `nodeApi` section of `node.json` into an `ApiConfig`, or fails naming the offending member:

- `listen`: a loopback address with an explicit port (`127.0.0.1:PORT` or `[::1]:PORT`); anything else is refused;
- `maximumBlobBytes`: the largest blob, at least 65536 (default 67108864);
- `sessions`: sessions served at once, 1 to 64 (default 8);
- `allowPrivateAddresses`: whether clients may reach private network peers (default false);
- `clients`: each client's allowance, `{"spending": N, "perRequest": N}`, by a name of 1 to 32 lowercase letters,
  digits, `-` or `_`.

`ApiConfig::to_json()` gives a document that parses back to the same configuration.
