# 0016: Public File Sharing shareUnavailable has no wire failure code

- Status: resolved
- Affected CR2SE module(s): Public File Sharing, Peer Protocol
- Upstream revision: [554246b](https://github.com/beothorn/CR2SE/tree/554246ba529f6f25e5a7d18350715f1d4d1ae69b)
- Specification/contract/pseudocode/vector sections: [File Sharing section 8](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/README.md#L449-L462), [section 20](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/README.md#L1112-L1114), [Peer Protocol failure codes](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/peer-protocol/README.md#L266-L281), [FS-04](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/acceptanceTests/README.md)
- Upstream issue/fix: [#21](https://github.com/beothorn/CR2SE/issues/21); fixed in [cbe4e31](https://github.com/beothorn/CR2SE/commit/cbe4e31056b98311f0e2b05075057038373a9062)

## Problem and evidence

Section 8 makes a `shareUnavailable` rejection the answer to "does this peer have
the file?" and states that "any rejection other than `shareUnavailable` does not
assert that the provider lacks the share". Section 20 asks error details to
distinguish it. But Peer Protocol defines no such failure code. The closest,
`not_available`, also means "concealed authorization failure", so a requester
cannot tell "this host does not have the share" from "this host refused you
without saying why".

## Minimal reproduction

1. Host H does not host share S. Requester R sends `manifest(S)`; H must reject
   before acceptance with `shareUnavailable`.
2. Host G hosts S but conceals a trust refusal for R; it rejects with `not_available`.

On the wire both rejections can only be `not_available`, so R cannot apply
section 8's rule, and a downloader that stops asking H after step 1 would equally
stop asking G.

## Expected behavior

A pre-acceptance rejection that means exactly "this provider does not currently
host the complete share" has its own uncharged code, distinct from concealed
refusals.

## Actual or ambiguous behavior

Implementations either invent a code (not interoperable), send `not_available`
(losing the meaning section 8 relies on) or send `invalid_request`.

## Impact

Multi-host downloaders cannot rank or skip hosts reliably, and independent
providers and requesters disagree on the wire value.

## Proposed protocol correction

Add a Peer Protocol failure code `share_unavailable`: an uncharged pre-acceptance
failure for a File Sharing `manifest` or `download` whose exact share ID the
provider does not currently host completely. A provider that prefers not to reveal
hosting may still send `not_available`, which never asserts absence. Add the code
to FS-04.

## TalkSphere handling

Until upstream decides, TalkSphere would send `not_available` and treat every
refusal as "unknown", never as proof of absence. That is a limitation, not a wire
change.

## Resolution

Fixed upstream in [cbe4e31](https://github.com/beothorn/CR2SE/commit/cbe4e31056b98311f0e2b05075057038373a9062): `share_unavailable` is the uncharged pre-acceptance code for a share the provider does not host; a host may still conceal with `not_available`, which never asserts absence (FS-04). TalkSphere implements the code.
