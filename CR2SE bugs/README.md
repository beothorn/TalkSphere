# CR2SE protocol bugs

Keep one confirmed, language-independent issue per Markdown file here so
[CR2SE](https://github.com/beothorn/CR2SE) can be corrected as TalkSphere grows.
Confirmed reports:

- [0001: Diagnostic payload pseudocode accepts a leading byte-order mark](0001-diagnostic-byte-order-mark.md) — resolved in [80f6795](https://github.com/beothorn/CR2SE/commit/80f6795864ecf060e23482ee42909da4a649ecf0).
- [0002: Key derivation precedes AUTH verification in pseudocode](0002-key-derivation-before-auth-verification.md) — resolved in [80f6795](https://github.com/beothorn/CR2SE/commit/80f6795864ecf060e23482ee42909da4a649ecf0).

- [0003: Ed25519 weak-point validation is not specified](0003-ed25519-weak-point-validation.md) — resolved upstream in [d40b627](https://github.com/beothorn/CR2SE/commit/d40b6278f24430e814d7fa82094f57261bfcac9f); reported as [#6](https://github.com/beothorn/CR2SE/issues/6), with local adoption tracked in the [Identity plan](../plans/3_Identity_module/PLAN.md).

- [0004: Secret cleanup guards start too late](0004-secret-cleanup-guards.md) — resolved upstream in [d40b627](https://github.com/beothorn/CR2SE/commit/d40b6278f24430e814d7fa82094f57261bfcac9f); reported as [#7](https://github.com/beothorn/CR2SE/issues/7), with local adoption tracked in the [Identity plan](../plans/3_Identity_module/PLAN.md).

- [0005: Board duplicate-member pseudocode contradicts mandatory rejection](0005-board-duplicate-json-members.md) — resolved upstream as [#8](https://github.com/beothorn/CR2SE/issues/8).
- [0006: Board precondition validation contradicts required nonempty names](0006-board-precondition-validation.md) — resolved upstream as [#9](https://github.com/beothorn/CR2SE/issues/9).

- [0007: Check timeout charging after provider commitment is ambiguous](0007-check-timeout-settlement.md) — resolved upstream as [#10](https://github.com/beothorn/CR2SE/issues/10).

- [0008: Storage timestamps precede durable acceptance](0008-storage-acceptance-time-before-durability.md) — resolved upstream as [#11](https://github.com/beothorn/CR2SE/issues/11).

- [0009: Unavailable authorized Storage byte has no distinct wire report](0009-storage-byte-unavailable-report.md) — resolved upstream as [#12](https://github.com/beothorn/CR2SE/issues/12).
- [0010 — Feed read output omits the selector](0010-feed-read-selector.md) — resolved upstream ([#15](https://github.com/beothorn/CR2SE/issues/15)).
- [0011 — Feed merge uses inconsistent identity keys](0011-feed-merge-identity.md) — resolved upstream ([#16](https://github.com/beothorn/CR2SE/issues/16)).
- [0012: Discovery pseudocode hashes the identity discovery key](0012-discovery-identity-key-pseudocode.md) — resolved upstream as [#17](https://github.com/beothorn/CR2SE/issues/17).
- [0013: Discovery record validation pseudocode accepts issuedAt equal to expiresAt](0013-discovery-record-time-validation.md) — resolved upstream as [#18](https://github.com/beothorn/CR2SE/issues/18).
- [0014: Discovery candidate pseudocode drops equivocating address records](0014-discovery-candidate-deduplication.md) — resolved upstream as [#19](https://github.com/beothorn/CR2SE/issues/19).
- [0015: Discovery retention check has no distinct report for an absent placement](0015-discovery-absent-placement-report.md) — resolved upstream as [#20](https://github.com/beothorn/CR2SE/issues/20).
- [0016: Public File Sharing shareUnavailable has no wire failure code](0016-file-sharing-share-unavailable-code.md) — resolved upstream as [#21](https://github.com/beothorn/CR2SE/issues/21).
- [0017: File Sharing pseudocode checks share availability after reserving payment](0017-file-sharing-download-pseudocode-order.md) — resolved upstream as [#22](https://github.com/beothorn/CR2SE/issues/22).
- [0018: File Sharing catalog pseudocode omits expiry, availability and more](0018-file-sharing-catalog-pseudocode.md) — resolved upstream as [#23](https://github.com/beothorn/CR2SE/issues/23).
- [0019: File Sharing manifests make share size depend on piece size and move in one unresumable transfer](0019-file-sharing-manifest-bounds-share-size.md) — resolved upstream as [#24](https://github.com/beothorn/CR2SE/issues/24).
- [0020: Computation result conversion is both billed and unbilled](0020-computation-result-conversion-timing.md) — resolved upstream as [#25](https://github.com/beothorn/CR2SE/issues/25).
- [0021: Computation results have no advertised size bound, and an oversized one is free](0021-computation-unbounded-result-size.md) — resolved upstream as [#26](https://github.com/beothorn/CR2SE/issues/26).

Use filenames such as `0001-short-description.md`, choosing the next unused
number, and copy [TEMPLATE.md](TEMPLATE.md). Link the exact upstream revision
and sections. Include a minimal trace, conflicting statements or vector that
another implementation can reproduce, expected/actual behavior, impact and a
proposed resolution. Distinguish evidence from open questions.

Suitable reports include ambiguous wire encodings, contradictory state
transitions, incorrect pseudocode/vectors, missing interoperability rules and
language-independent security or recovery defects. Rust compiler errors,
ownership constraints, crate selection, performance preferences and bugs in
our own code do not belong here. A missing TalkSphere implementation is not a
protocol defect. Do not silently turn a local workaround into a protocol rule.

Maintain each report's status (`open`, `reported upstream`, `resolved`, or
`invalid`) and add upstream issue/fix links when available. For every newly
confirmed defect, search open and closed issues and create a
GitHub issue in [beothorn/CR2SE](https://github.com/beothorn/CR2SE/issues) unless an
existing issue already covers it. This workflow is authorized by the user; keep
the local report as evidence and record the confirmed issue URL. If filing fails,
leave the report open and document the blocker rather than claiming publication.

## Build, run and validate

These reports are documentation and need no separate executable. From the
repository root, build with `cargo build --locked`, run the overview with
`cargo run --locked -- --help`, and test with `cargo test --locked`. When a
report has an executable reproducer, put its test in the owning module and
record the exact invocation in the report.
