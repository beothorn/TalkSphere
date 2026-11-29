# Failures and uncertain outcomes

Code preserves every specified version-one machine meaning; unknown remote strings
become Unknown, a generic service failure with no automatic retry. parse and wire
translate known spellings. classify maps typed local refusal, concealing access
as not_available when requested; Unknown effects cannot become an uncharged wire
failure. TermsChanged and PriceRejected remain explicit choices when the caller
knows the more precise context. error supplies a local category without replacing
the retained Code or interpreting diagnostic text.

storage_byte_unavailable is the distinct uncharged, challenge-bound report that an
authorized active Storage byte cannot be returned, defined by
[CR2SE issue #12](https://github.com/beothorn/CR2SE/issues/12). It maps to a
local evidence-unavailable category; every other refusal stays generic.
discovery_record_unavailable is the equivalent report for an authorized included
Discovery retention check whose retained bytes cannot be read, defined by
[CR2SE 554246b](https://github.com/beothorn/CR2SE/commit/554246ba529f6f25e5a7d18350715f1d4d1ae69b).
unavailable_for(service) returns the code of the checked family (Storage or
Discovery) and nothing for any other; a provider endpoint sends the code of the
check it served, and a requester accepts only its own family's code.
share_unavailable is the uncharged pre-acceptance rejection of a File Sharing
manifest or download for a share the provider does not host completely
([CR2SE cbe4e31](https://github.com/beothorn/CR2SE/commit/cbe4e31056b98311f0e2b05075057038373a9062)); only
it means the provider lacks the share.

Failure contains Code and optional untrusted UTF-8 diagnostic. parse decodes one
validated failure Message without financial effects. record emits only defined
codes and checks the1024-byte diagnostic bound before allocating controls. This
codec alone does not prove rollback. Keep diagnostics free of payloads/secrets;
never log peer text as trusted facts.

abort_provider requires receiving Invoke authority, original provider Association,
separate Services Coordinate/Observe grants and the correct local Coordinator.
It records/delivers an abort and confirms the final Aborted phase before returning
a failure suitable for this accepted exchange. Committed/uncertain outcomes or
failed delivery cannot claim uncharged failure. Quote/pre-acceptance refusals have
no admitted operation and use the bounded codec directly under exchange ordering.

ResultReceiver accepts failure before result.end and discards provisional bodies.
It retains diagnostics provisionally; only normal completion applies the original
provider's explicit failure via Coordinator.decline and acknowledged abort. A lost
END, CANCEL, truncation or disconnect retains Unknown and its original hold. Failure
after result.end is a protocol error and cannot replace successful output. No path
adds generic remote job-status, automatic work retry or rollback of committed work.
