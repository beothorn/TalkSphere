# Computation walkthrough

A provider with a `computation` section and two outbound-only clients on one machine. Both clients hold the provider's
credits; the provider trusts `k` but not `u`.

Run it from the repository root after `cargo build --locked`:

```sh
docs_technical/computation/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
```

Identities and operation IDs differ on every run, and measured times vary. The output below is from a real run with the
temporary directory removed from paths. What to notice:

- `fib.js` runs for 236 ms of a 5000 ms limit. The maximum price of 5 was reserved, but only 1 credit is charged: one
  credit per second, rounded up, with a minimum of one.
- A language error is a billed completion (`executionError`) whose diagnostic is untrusted text.
- An endless loop is stopped at its 2000 ms limit and charged the maximum, 2.
- A 10 s limit would cost up to 10, more than `--max-spend 5`, so it is refused before anything is sent.
- `compute-check` runs the earlier `sort` computation (run quietly by the script) again on `k`'s own worker. The texts
  match, so it passes; the provider is neither contacted nor paid.
- `u` holds credits but the provider does not trust it, so it is refused before anything runs and nothing is charged.
- `k` spent 5 of its 100 credits: 1 + 1 + 1 + 2.

```text
$ talksphere node-ctl --node-root k compute --via cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q --file fib.js --max-ms 5000 --max-spend 5
{
  "billedMilliseconds": 236,
  "maximumPrice": 5,
  "operation": "fcd08cd0aefd04d23220abf124b49311",
  "outcome": "result",
  "price": 1,
  "provider": "cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q",
  "result": "fib(20) = 6765"
}

$ talksphere node-ctl --node-root k compute --via cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q --source JSON.parse("{not json") --max-ms 1000 --max-spend 1
{
  "billedMilliseconds": 9,
  "diagnostic": "SyntaxError: key must be a string at line 1 column 2 (unknown at :1:11)\n    at <main> (unknown at :1:11)",
  "maximumPrice": 1,
  "operation": "c0ddf4fbd3b7049903fda9930563884b",
  "outcome": "executionError",
  "price": 1,
  "provider": "cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q"
}

$ talksphere node-ctl --node-root k compute --via cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q --source for (;;) {} --max-ms 2000 --max-spend 2
{
  "billedMilliseconds": 2000,
  "maximumPrice": 2,
  "operation": "300931416ae6ff9a1f505a0332f0a150",
  "outcome": "timeLimitReached",
  "price": 2,
  "provider": "cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q"
}

$ talksphere node-ctl --node-root k compute --via cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q --source 1 --max-ms 10000 --max-spend 5
error: insufficient: the maximum price exceeds the spending bound

$ talksphere node-ctl --node-root k compute-check --operation d1d70e82135002d1f7f8e231d132f556 --deterministic
{
  "checkedOutcome": "result",
  "checkedResult": "1 < 2 < 3",
  "deterministic": true,
  "operation": "d1d70e82135002d1f7f8e231d132f556",
  "outcome": "pass",
  "provider": "cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q"
}

$ talksphere node-ctl --node-root u compute --via cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q --source 1 --max-ms 1000 --max-spend 1
error: denied: the peer did not authorize the request

$ talksphere node-ctl --node-root k balance --peer cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q
{
  "issued": 0,
  "owned": 95,
  "peer": "cr2se:3QQESMBG2FQBG22JY6P5LOB2MY2PDGDVMPJ5QFON4VXAQZYHVE6Q",
  "trust": 1
}
```
