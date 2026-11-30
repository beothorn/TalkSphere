# Computation runtimes

`installed()` lists the runtime pairs this build can execute: JavaScript under the version name `JAVASCRIPT_VERSION`
("ECMAScript 2024"). A runtime name received from a peer is only ever compared with this list; it never selects a
program. The submodules are the runtime pair, the engine, the worker process and its launcher.
