# Node API client tokens

Each client has a random 32-byte token, given to it as padded Base64 in an owner-only file. The node keeps only the
token's SHA-256 in a client list (`clients.json`).

- `create(clients, name, token_file)`: makes a token for a new client and writes it to the new file `token_file`. Fails
  `Name` for a name other than 1 to 32 lowercase letters, digits, `-` or `_`, `Exists` for a known client, `File` when
  the file exists or cannot be made, `Random` or `Store`.
- `revoke(clients, name)`: removes the client; fails `Exists` for an unknown one.
- `names(clients)`: the client names.
- `match_token(clients, presented)`: the client a presented token belongs to, comparing every stored hash in constant
  time; nothing for a malformed token or an unreadable list.
- `valid_name(name)`: the name rule above.

`Attempts` slows down failed openings: `failed(now)` doubles the wait (from 100 ms up to five seconds), `wait(now)` says
how long the next opening must wait and `succeeded()` clears it.
