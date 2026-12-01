# Node API listener

`Listener::start(address, server, sessions)` binds the loopback address and serves each accepted connection as one
session, at most `sessions` at once; a connection beyond that is closed at once. It fails when the address cannot be
bound. `address()` is the bound address. Dropping the listener stops accepting, ends every session's reads and waits for
the sessions to finish.
