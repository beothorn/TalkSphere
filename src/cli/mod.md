# CLI entry point

`run(arguments)` takes operating-system arguments excluding the executable name,
validates UTF-8 and dispatches documented commands. It prints help/version on
stdout, usage/runtime failures on stderr, and returns exit status 0 for help or
version or successful administration/shutdown, 2 for invalid input, and 1 for
runtime failure. Operational commands install shared stderr logging at composition;
only explicit identity-init generates keys. Configured serve runs real Transport.

Explicit identity-init and identity-show commands require --identity-store DIRECTORY.
They return only the public canonical ID; initialization never overwrites keys and
inspection never generates them. The Linux protected store enforces ownership and
permissions; unsupported platforms fail explicitly. Detailed command/option help
is available through help identity-init, help identity-show and help --identity-store.

serve options are exact flag/value pairs validated without I/O. They select an
explicit identity directory, listener, explicit or stored contacts, finite Transport
budgets and handshake/shutdown milliseconds. Detailed help for every spelling
shares the server-options topic. Invalid syntax or policy exits 2 before startup.

`compute-worker` is a hidden command a node starts once per computation: it reads one request on stdin, limits its own
CPU time, address space, open files and core dumps, evaluates the source and writes one reply line on stdout. It takes no
arguments, logs nothing and exits 1 when it cannot serve the request; `help compute-worker` shows the Computation topic.
