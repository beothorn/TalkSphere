# Fresh-clone transcripts

Evidence that [RUNBOOK.md](../RUNBOOK.md) works from nothing. A new clone of the repository (commit `36d0df2`, then
`git pull` of the one fix below) was built with `cargo build --locked` (2 m 33 s) into its own `target/`, and then:

- [`story.txt`](story.txt): `docs_technical/poc/story.sh` end to end. It exits 0, Bob's recovered bytes equal the original, three
  providers hold leases at the end, and no log holds the plaintext. (`ctl` in the transcript is the script's shorthand for
  `talksphere node-ctl`.)
- [`fresh-clone-tests.txt`](fresh-clone-tests.txt): the PoC suites with `REQUIRE_PYTHON_INTEROP=1` (Python 3.14.4,
  `cryptography` 46.0.5). The file is two runs, kept as they happened:
  1. The first run passed the crash matrix (6 tests) and `interop_python`, then `interop_python_api` **failed**: `cargo
     test --test NAME` does not build examples, and that test needs `examples/node_api_client`. The runbook check found it.
  2. The test now builds the example itself when it is missing (commit "Build the Rust example client when a partial test
     run left it out"). The second run passed `interop_python`, `interop_python_api`, `poc_fixtures` (2) and
     `poc_process` (8: AT-E02, AT-E03, AT-E06 x3, AT-E07 and two golden captures).

The abuse suite, the Node API suite and the full `cargo test --locked` were run in the working checkout; see the
[report](../REPORT.md).
