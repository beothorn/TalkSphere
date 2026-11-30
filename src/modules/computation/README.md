# Computation

Status: **in progress** (roadmap milestone 21, [plan](../../../plans/20_Computation_module/PLAN.md)).

Paid, time-bounded evaluation of requester-supplied JavaScript, following
[CR2SE Computation](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/computation/README.md)
at [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5).

## Engine decision

The JavaScript engine is [Boa](https://github.com/boa-dev/boa) (`boa_engine`, pinned to `=0.22.0` with default features
off):

- **It fits the crate.** Boa is pure Rust, so the crate keeps `unsafe_code = "forbid"` in its own code and needs no C
  toolchain.
- **It has no host facilities.** Without runtime extensions it is ECMAScript only: no files, network, timers, process or
  console. Tests check that `require`, `process`, `fetch`, `setTimeout` and similar names do not exist.
- **It matches the specification.** It returns a script's completion value and implements the ECMAScript `String`
  conversion; an empty source evaluates to `undefined`.

The pair is advertised as `("javascript", "ECMAScript 2024")`, because the engine passes the subset this module relies
on: evaluation values, `String` conversion, errors, and the empty source.

Alternatives considered:

- QuickJS or Lua bindings would be faster, but need a C toolchain and `unsafe` bindings.
- An external interpreter process (for example `node`) would make the advertised runtime depend on whatever is
  installed, and a peer-chosen runtime must never select a program.

Boa is the largest dependency in the crate.

## Running

```sh
cargo test --locked --lib computation
```
