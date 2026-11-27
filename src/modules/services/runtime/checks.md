# Evidence-check coordination

admit_check requires coordinator authority, exact registered implementation,
explicit authenticated role consent, challenge-only input, full quote hash,
current Board terms and installed remote Rules. Local-only checks fail Unsupported.
It records accepted challenge/price/issuer/timing/allowance before a real positive
Ledger hold. Included checks reserve only their existing finite entitlement;
in-flight attempts hold a slot without consuming it; complete responses consume
it, confirmed incomplete/aborted attempts release it and ambiguous delivery retains
an Unknown guard. Mutable
Board/issuer/version changes cannot reset a stable allowance.

supply_input independently validates check challenge rules. A local provider start
journals its attempt, calls only Provider.evidence under the accepted response
budget, validates complete evidence and retains it durably. It never receives the
expected byte. Re-reading evidence is not a recovery strategy after reply loss.
Paid checks prepare/commit the original Ledger charge; included checks perform
no Ledger reservation or financial effect. Complete valid wrong evidence may be
paid fail; malformed/incomplete evidence cannot authorize a charge.

outbound_check records one requester dispatch and returns the defined challenge.
check_sent records a trusted local complete-send clock stamp. receive_check accepts
only complete original-provider/stream evidence with local receive timing, rejects
known lateness and preserves the first retained response. check_timeout records
an observed deadline without complete valid evidence as an uncharged abort;
callers must order local receive/timer observations and cannot synthesize this from
an IPC disconnect. A different clock epoch remains unknown rather than proof of
elapsed time. Late data cannot resurrect an aborted check.

check_evidence returns complete retained evidence only after durable local success.
check_outcome runs only for the local requester with private expectations and
retained timing; no automatic refund or trust update follows. Missing evidence is
Inconclusive. Ordinary result/verify APIs reject check-purpose records so evidence
cannot be mistaken for a provider-calculated correctness outcome.

The uncharged timeout above is requester-local. A provider's already durable commit
is never reversed from response loss; the two local credit views may disagree.
[Upstream issue #10](https://github.com/beothorn/CR2SE/issues/10) requests clarification.
No cross-peer zero-charge guarantee, automatic refund or invented wire receipt
protocol is implied. Paid-check network composition must revisit that finding.

admit_check compares the exact immutable Agreement.Terms (price, response interval
and mode/entitlement) against installed current rules before reservation. A mutable
local callback cannot silently change the peer-approved snapshot. completed_check
returns the original check Invocation and complete evidence only after the same
acknowledged commitment required by check_evidence, allowing wire composition to
bind roles/quote/price without accessing private coordinator records.

check_delivery records provider-owned included-response observations only after
local commitment. Paid effects cannot be undone through this port. A consumed or
released observation is immutable; Unknown cannot silently become Incomplete.
check_allowance exposes local reservation/consumption under Observe permission.
Concurrent admission counts reserved, consumed and unknown matching owner scopes,
retains original limits across all history and releases only acknowledged aborts
or definitively incomplete responses. Journal uncertainty requires authoritative
reload; delivery-write failures do not silently change local guard accounting.

check_unavailable accepts a timely report only for a paid Storage check or an
included Discovery check on the original stream. On the provider, an included
check whose evidence is unreadable is durably marked before the refusal is sent,
so its allowance stays consumed.
