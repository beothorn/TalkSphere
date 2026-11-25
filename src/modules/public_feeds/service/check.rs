//! The feed check: local verification of one successful `read` result (specification section 12 and acceptance case PF-11).
//!
//! Callers: the requester client and the reader. The check sends nothing to the publisher and costs nothing; it is included in each successful invocation. The reader
//! computes the outcome itself from what it holds (the publisher it meant to read, the price it agreed to, its original request, the offering limits and the complete output)
//! and never trusts a provider's claim that a result passed. A pass proves signed, hash-correct, in-bounds and correctly selected, ordered and priced messages; it does not prove
//! that every message was returned, that `more` is true, or that anything is true or safe. The outcome changes no trust and refunds no credits.
use crate::modules::{
    identity::api::IdentityId,
    public_feeds::{message::Message, selector::ReadRequest, signing, terms::Limits},
};

/// The most messages the check will examine; a larger output cannot be completely verified within this local budget.
pub const LOCAL_CHECK_MESSAGES: usize = 1024;

/// The reader-computed outcome of a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Metadata, selection, ordering, count, response size, hashes, signatures and price are all consistent.
    Pass,
    /// A complete output is available but at least one pass condition is false.
    Fail,
    /// Required data is unavailable or a local resource limit prevents a complete check.
    Inconclusive,
}

impl Outcome {
    /// The logical name: `pass`, `fail` or `inconclusive`.
    pub fn name(self) -> &'static str {
        tracing::trace!("Reading a check outcome name");
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Inconclusive => "inconclusive",
        }
    }
}

/// The output as the reader received it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received {
    /// No output is available.
    Missing,
    /// An output exists but its structure is not a valid read output (wrong types or fixed lengths).
    Malformed,
    /// A structurally complete output.
    Complete {
        /// The echoed selector name, or `None` when the output has none.
        selector: Option<String>,
        /// The returned messages in claimed order.
        messages: Vec<Message>,
        /// The provider's `more` claim.
        more: bool,
        /// The price the output states.
        price: u64,
    },
}

/// What the reader holds about one `read`. `None` means the value is unavailable.
#[derive(Debug, Clone)]
pub struct Evidence {
    /// The identity whose feed the reader meant to read: the authenticated provider.
    pub publisher: Option<IdentityId>,
    /// The read price the reader accepted from the selected offering.
    pub agreed_price: Option<u64>,
    /// The reader's original request.
    pub request: Option<ReadRequest>,
    /// The selected offering's limits.
    pub limits: Option<Limits>,
    /// The output that was returned.
    pub received: Received,
}

/// Judge one result. Missing inputs or an unbounded check budget are inconclusive; otherwise any false condition fails and all true passes.
pub fn evaluate(evidence: &Evidence) -> Outcome {
    tracing::trace!("Judging a feed read result locally");
    let (Some(publisher), Some(agreed), Some(request), Some(limits)) = (
        evidence.publisher,
        evidence.agreed_price,
        evidence.request.as_ref(),
        evidence.limits.as_ref(),
    ) else {
        return Outcome::Inconclusive;
    };
    let (selector, messages, price) = match &evidence.received {
        Received::Missing => return Outcome::Inconclusive,
        Received::Malformed => return Outcome::Fail,
        Received::Complete {
            selector,
            messages,
            more,
            price,
        } => {
            if messages.len() > LOCAL_CHECK_MESSAGES {
                return Outcome::Inconclusive;
            }
            // An empty result with `more` set is self-contradictory.
            if messages.is_empty() && *more {
                return Outcome::Fail;
            }
            (selector, messages, *price)
        }
    };
    let selector_matches = selector.as_deref() == Some(request.selector.name());
    let consistent = selector_matches
        && price == agreed
        && request.check_limit(limits.maximum_results).is_ok()
        && messages.len() as u64 <= u64::from(request.limit)
        && messages_pass(messages, publisher, request, limits);
    if consistent {
        Outcome::Pass
    } else {
        Outcome::Fail
    }
}

// Every message verifies for the publisher, satisfies the selector and cursor, strictly descends in `(publishedAt, messageId)` order and the canonical bytes
// together stay within the response bound.
fn messages_pass(
    messages: &[Message],
    publisher: IdentityId,
    request: &ReadRequest,
    limits: &Limits,
) -> bool {
    let mut total: u64 = 0;
    let mut previous: Option<(u64, [u8; 32])> = None;
    for message in messages {
        let c = &message.content;
        let pair = (c.published_at, c.message_id);
        let length = c.canonical_len().ok();
        let in_bounds = length
            .and_then(|n| total.checked_add(n))
            .is_some_and(|sum| sum <= limits.maximum_response_bytes);
        let ordered = previous.is_none_or(|p| pair < p);
        if signing::verify(message, publisher, limits).is_err()
            || !request.selector.matches(c.published_at)
            || !request
                .cursor
                .is_none_or(|cursor| cursor.admits(c.published_at, &c.message_id))
            || !ordered
            || !in_bounds
        {
            return false;
        }
        total += length.unwrap_or(0);
        previous = Some(pair);
    }
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::messaging::ports::Signer;
    use crate::modules::public_feeds::{
        message::tests::wide,
        selector::{Cursor, Selector},
        signing::tests::VectorPublisher,
        store::tests::message,
    };

    /// The honest PF-05 result: `[m3, m2]` for latest/limit 2 at price 3.
    pub(crate) fn good() -> Evidence {
        Evidence {
            publisher: Some(VectorPublisher::new().identity()),
            agreed_price: Some(3),
            request: Some(ReadRequest::latest(2)),
            limits: Some(wide()),
            received: Received::Complete {
                selector: Some("latest".into()),
                messages: vec![message(3, 101, "m3"), message(2, 100, "m2")],
                more: true,
                price: 3,
            },
        }
    }

    // The honest result after `edit` changed the returned messages, selector, `more` claim or price.
    fn with_parts(
        edit: impl FnOnce(&mut Vec<Message>, &mut Option<String>, &mut bool, &mut u64),
    ) -> Evidence {
        let mut e = good();
        if let Received::Complete {
            selector,
            messages,
            more,
            price,
        } = &mut e.received
        {
            edit(messages, selector, more, price);
        }
        e
    }
    fn with_messages(edit: impl FnOnce(&mut Vec<Message>)) -> Evidence {
        with_parts(|m, _, _, _| edit(m))
    }
    fn with_selector(edit: impl FnOnce(&mut Option<String>)) -> Evidence {
        with_parts(|_, s, _, _| edit(s))
    }
    fn with_price(edit: impl FnOnce(&mut u64)) -> Evidence {
        with_parts(|_, _, _, p| edit(p))
    }
    fn with_more(edit: impl FnOnce(&mut Vec<Message>, &mut bool)) -> Evidence {
        with_parts(|m, _, more, _| edit(m, more))
    }

    // PF-11: the good complete page passes and so do an empty page, a cursor page and a `since` page that satisfy their own request.
    #[test]
    fn honest_results_pass() {
        assert_eq!(evaluate(&good()), Outcome::Pass);
        assert_eq!(Outcome::Pass.name(), "pass");
        let empty = with_more(|m, more| {
            m.clear();
            *more = false;
        });
        assert_eq!(evaluate(&empty), Outcome::Pass);
        let mut cursor = good();
        cursor.request = Some(ReadRequest::latest(2).after(&message(4, 102, "x")));
        assert_eq!(evaluate(&cursor), Outcome::Pass);
        let mut since = good();
        since.request = Some(ReadRequest {
            selector: Selector::Since {
                from_inclusive: 100,
            },
            cursor: None,
            limit: 2,
        });
        if let Received::Complete { selector, .. } = &mut since.received {
            *selector = Some("since".into());
        }
        assert_eq!(evaluate(&since), Outcome::Pass);
    }

    // PF-11: a missing or different selector fails even though every returned message satisfies the original selector.
    #[test]
    fn a_missing_or_different_selector_fails() {
        assert_eq!(evaluate(&with_selector(|s| *s = None)), Outcome::Fail);
        assert_eq!(
            evaluate(&with_selector(|s| *s = Some("since".into()))),
            Outcome::Fail
        );
        assert_eq!(
            evaluate(&with_selector(|s| *s = Some("Latest".into()))),
            Outcome::Fail
        );
    }

    // PF-11/PF-04: tampering with a body, signature, hash or attachment, a wrong feed owner, a foreign message and a wrong price each fail.
    #[test]
    fn tampering_and_wrong_terms_fail() {
        assert_eq!(
            evaluate(&with_messages(|m| m[0].content.body.push('!'))),
            Outcome::Fail
        );
        assert_eq!(
            evaluate(&with_messages(|m| m[1].publisher_signature[0] ^= 1)),
            Outcome::Fail
        );
        assert_eq!(
            evaluate(&with_messages(|m| m[0].message_hash[3] ^= 1)),
            Outcome::Fail
        );
        assert_eq!(evaluate(&with_price(|p| *p = 4)), Outcome::Fail);
        let mut other = good();
        other.publisher = Some(crate::modules::identity::api::IdentityId([7; 32]));
        assert_eq!(evaluate(&other), Outcome::Fail);
        let mut price = good();
        price.agreed_price = Some(2);
        assert_eq!(evaluate(&price), Outcome::Fail);
        let stranger = crate::modules::messaging::test_support::TestIdentity::new(9);
        let content = crate::modules::public_feeds::store::text_content(
            [5; 32],
            stranger.identity(),
            100,
            "x",
            vec![],
        );
        let foreign =
            crate::modules::public_feeds::signing::sign(&stranger, content, &wide()).unwrap();
        assert_eq!(evaluate(&with_messages(|m| m[1] = foreign)), Outcome::Fail);
    }

    // PF-11: order, duplicates, selector bounds, the cursor, the count and the response bound are checked, not asserted by the provider.
    #[test]
    fn selection_ordering_and_bounds_fail_when_violated() {
        assert_eq!(evaluate(&with_messages(|m| m.reverse())), Outcome::Fail);
        assert_eq!(
            evaluate(&with_messages(|m| m[1] = m[0].clone())),
            Outcome::Fail
        );
        assert_eq!(
            evaluate(&with_messages(|m| m.push(message(1, 100, "m1")))),
            Outcome::Fail
        );
        let mut since = good();
        since.request = Some(ReadRequest {
            selector: Selector::Since {
                from_inclusive: 101,
            },
            cursor: None,
            limit: 2,
        });
        if let Received::Complete { selector, .. } = &mut since.received {
            *selector = Some("since".into());
        }
        assert_eq!(evaluate(&since), Outcome::Fail);
        let mut cursor = good();
        cursor.request = Some(ReadRequest {
            selector: Selector::Latest,
            cursor: Some(Cursor {
                before_published_at: 101,
                before_message_id: [3; 32],
            }),
            limit: 2,
        });
        assert_eq!(evaluate(&cursor), Outcome::Fail);
        let mut tight = good();
        let mut limits = wide();
        limits.maximum_response_bytes = good_total() - 1;
        tight.limits = Some(limits);
        assert_eq!(evaluate(&tight), Outcome::Fail);
        let mut exact = good();
        let mut limits = wide();
        limits.maximum_response_bytes = good_total();
        exact.limits = Some(limits);
        assert_eq!(evaluate(&exact), Outcome::Pass);
        let mut excess = good();
        excess.request = Some(ReadRequest::latest(1));
        assert_eq!(evaluate(&excess), Outcome::Fail);
        let mut over_max = good();
        let mut limits = wide();
        limits.maximum_results = 1;
        over_max.limits = Some(limits);
        assert_eq!(evaluate(&over_max), Outcome::Fail);
        assert_eq!(
            evaluate(&with_more(|m, more| {
                m.clear();
                *more = true;
            })),
            Outcome::Fail
        );
        assert_eq!(
            evaluate(&with_messages(|m| m[0].content.attachments.push(
                crate::modules::public_feeds::message::Attachment::new("a/b", None, None, vec![1])
                    .unwrap()
            ))),
            Outcome::Fail
        );
    }

    // The summed canonical length of the honest result.
    fn good_total() -> u64 {
        let Received::Complete { messages, .. } = good().received else {
            unreachable!()
        };
        messages
            .iter()
            .map(|m| m.content.canonical_len().unwrap())
            .sum()
    }

    // PF-11: a structurally invalid output fails; a missing publisher, price, request, limits or output is inconclusive and never a pass; too many messages for the local budget is inconclusive.
    #[test]
    fn unavailable_evidence_is_inconclusive() {
        let mut malformed = good();
        malformed.received = Received::Malformed;
        assert_eq!(evaluate(&malformed), Outcome::Fail);
        let clears: [fn(&mut Evidence); 5] = [
            |e| e.publisher = None,
            |e| e.agreed_price = None,
            |e| e.request = None,
            |e| e.limits = None,
            |e| e.received = Received::Missing,
        ];
        for clear in clears {
            let mut e = good();
            clear(&mut e);
            assert_eq!(evaluate(&e), Outcome::Inconclusive);
        }
        let big = with_messages(|m| {
            let one = m[0].clone();
            m.resize(LOCAL_CHECK_MESSAGES + 1, one);
        });
        assert_eq!(evaluate(&big), Outcome::Inconclusive);
        assert_eq!(
            (Outcome::Fail.name(), Outcome::Inconclusive.name()),
            ("fail", "inconclusive")
        );
    }
}
