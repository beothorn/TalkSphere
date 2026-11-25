//! Byte-bounded page selection from one snapshot (specification section 10).
//!
//! Callers: the read service's provider. Given one consistent snapshot, the selection keeps the messages the offering permits, applies the selector, then the
//! exclusive cursor, orders newest first (time descending, then unsigned message ID descending) and takes consecutive messages until the limit or the response
//! byte bound is reached. It never skips a larger message to fit smaller older ones, and the response bytes are the sum of canonical message lengths, not any
//! transport overhead. `more` is exactly whether another matching message follows the last returned one.
use super::{error::Error, message::Message, selector::ReadRequest, terms::Limits};
use std::{cmp::Reverse, sync::Arc};

/// One selected page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The messages, newest first.
    pub messages: Vec<Arc<Message>>,
    /// Whether another matching message existed immediately after the last returned message.
    pub more: bool,
}

/// Select the page `request` asks for from `snapshot`.
/// # Errors
/// `Limit` when a canonical length does not fit `uint64` (a snapshot of messages that could not have been accepted).
pub fn select(
    snapshot: Vec<Arc<Message>>,
    request: &ReadRequest,
    limits: &Limits,
) -> Result<Page, Error> {
    tracing::trace!("Selecting a feed page from one snapshot");
    // Only messages the selected offering permits are candidates, so the first match always fits the response bound.
    let mut candidates: Vec<Arc<Message>> = snapshot
        .into_iter()
        .filter(|m| m.content.validate(limits).is_ok())
        .filter(|m| request.selector.matches(m.content.published_at))
        .filter(|m| {
            request
                .cursor
                .is_none_or(|c| c.admits(m.content.published_at, &m.content.message_id))
        })
        .collect();
    candidates.sort_by_key(|m| Reverse((m.content.published_at, m.content.message_id)));
    let mut messages = Vec::new();
    let mut total: u64 = 0;
    let mut more = false;
    for message in candidates {
        let length = message.content.canonical_len()?;
        let fits = total
            .checked_add(length)
            .is_some_and(|sum| sum <= limits.maximum_response_bytes);
        if messages.len() as u64 >= u64::from(request.limit) || !fits {
            more = true;
            break;
        }
        total += length;
        messages.push(message);
    }
    Ok(Page { messages, more })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::public_feeds::{
        message::tests::wide,
        selector::Cursor,
        store::{
            Feed,
            tests::{message, store},
        },
    };

    // The acceptance feed: m1=(100,id1), m2=(100,id2), m3=(101,id3) with id1 < id2.
    fn acceptance() -> Vec<Arc<Message>> {
        vec![
            Arc::new(message(1, 100, "m1")),
            Arc::new(message(2, 100, "m2")),
            Arc::new(message(3, 101, "m3")),
        ]
    }

    fn ids(page: &Page) -> Vec<u8> {
        page.messages
            .iter()
            .map(|m| m.content.message_id[0])
            .collect()
    }

    // PF-05: latest with limit 2 returns [m3, m2] with more, then the exclusive cursor after m2 returns [m1] without more; ordering is time then unsigned ID descending.
    #[test]
    fn latest_pages_are_newest_first_and_exclusive() {
        let first = select(acceptance(), &ReadRequest::latest(2), &wide()).unwrap();
        assert_eq!((ids(&first), first.more), (vec![3, 2], true));
        let request = ReadRequest::latest(2).after(&first.messages[1]);
        let second = select(acceptance(), &request, &wide()).unwrap();
        assert_eq!((ids(&second), second.more), (vec![1], false));
        // The arrival order of the snapshot never changes the order.
        let mut shuffled = acceptance();
        shuffled.reverse();
        assert_eq!(
            select(shuffled, &ReadRequest::latest(3), &wide()).unwrap(),
            select(acceptance(), &ReadRequest::latest(3), &wide()).unwrap()
        );
    }

    // PF-06: since 101 gives [m3]; the interval [100,101) gives [m2, m1] and excludes m3 at its upper bound; the adjacent [101,102) gives [m3] with no duplicate.
    #[test]
    fn since_and_interval_boundaries() {
        let run = |text: (&str, Option<u64>, Option<u64>)| {
            let request = ReadRequest::from_parts(text.0, text.1, text.2, None, None, 10).unwrap();
            select(acceptance(), &request, &wide()).unwrap()
        };
        assert_eq!(ids(&run(("since", Some(101), None))), vec![3]);
        assert_eq!(ids(&run(("interval", Some(100), Some(101)))), vec![2, 1]);
        assert_eq!(ids(&run(("interval", Some(101), Some(102)))), vec![3]);
        assert_eq!(ids(&run(("since", Some(100), None))), vec![3, 2, 1]);
    }

    // PF-07: the selector is applied before the cursor: a cursor inside an interval continues within it and never leaks messages outside it.
    #[test]
    fn the_selector_applies_before_the_cursor() {
        let request = ReadRequest::from_parts(
            "interval",
            Some(100),
            Some(101),
            Some(101),
            Some(&[3; 32]),
            10,
        )
        .unwrap();
        assert_eq!(
            ids(&select(acceptance(), &request, &wide()).unwrap()),
            vec![2, 1]
        );
        let request = ReadRequest::from_parts(
            "interval",
            Some(100),
            Some(101),
            Some(100),
            Some(&[2; 32]),
            10,
        )
        .unwrap();
        assert_eq!(
            ids(&select(acceptance(), &request, &wide()).unwrap()),
            vec![1]
        );
        let mut later = ReadRequest::latest(10);
        later.cursor = Some(Cursor {
            before_published_at: 0,
            before_message_id: [0; 32],
        });
        assert!(
            select(acceptance(), &later, &wide())
                .unwrap()
                .messages
                .is_empty()
        );
    }

    // PF-08: with messages of 200, 160 and 120 canonical bytes (the fixed overhead is 112) and caps 200/300, only the first is returned with more; the 160-byte message is not skipped to include the 120-byte one that would fit.
    #[test]
    fn selection_stops_at_the_first_non_fitting_message() {
        // The canonical length of a text-only message is 112 bytes of fixed overhead plus the body bytes.
        let overhead = 28 + 32 + 32 + 8 + 8 + 4;
        let body = |n: usize| "a".repeat(n - overhead);
        let feed = vec![
            Arc::new(message(3, 103, &body(200))),
            Arc::new(message(2, 102, &body(160))),
            Arc::new(message(1, 101, &body(120))),
        ];
        let lengths: Vec<u64> = feed
            .iter()
            .map(|m| m.content.canonical_len().unwrap())
            .collect();
        assert_eq!(lengths, vec![200, 160, 120]);
        let mut limits = wide();
        limits.maximum_message_bytes = 200;
        limits.maximum_response_bytes = 300;
        let page = select(feed.clone(), &ReadRequest::latest(10), &limits).unwrap();
        assert_eq!((ids(&page), page.more), (vec![3], true));
        // With room for the second message too, both are returned in order, then the byte bound stops before the third.
        limits.maximum_response_bytes = 360;
        let page = select(feed.clone(), &ReadRequest::latest(10), &limits).unwrap();
        assert_eq!((ids(&page), page.more), (vec![3, 2], true));
        limits.maximum_response_bytes = 480;
        let page = select(feed, &ReadRequest::latest(10), &limits).unwrap();
        assert_eq!((ids(&page), page.more), (vec![3, 2, 1], false));
    }

    // The limit stops the page, `more` is true only when something follows, and a limit equal to the match count has no more.
    #[test]
    fn more_means_another_match_follows() {
        let exact = select(acceptance(), &ReadRequest::latest(3), &wide()).unwrap();
        assert_eq!((exact.messages.len(), exact.more), (3, false));
        let short = select(acceptance(), &ReadRequest::latest(1), &wide()).unwrap();
        assert_eq!((ids(&short), short.more), (vec![3], true));
    }

    // PF-09: no match is an empty page without more; messages above the offering's limits are never returned and never block smaller ones.
    #[test]
    fn empty_pages_and_ineligible_messages() {
        let empty = select(
            acceptance(),
            &ReadRequest::from_parts("since", Some(500), None, None, None, 2).unwrap(),
            &wide(),
        )
        .unwrap();
        assert_eq!((empty.messages.len(), empty.more), (0, false));
        assert!(
            select(vec![], &ReadRequest::latest(2), &wide())
                .unwrap()
                .messages
                .is_empty()
        );
        let big = Arc::new(message(9, 999, &"b".repeat(500)));
        let mut feed = acceptance();
        feed.push(big);
        let mut limits = wide();
        limits.maximum_body_bytes = 100;
        let page = select(feed, &ReadRequest::latest(10), &limits).unwrap();
        assert_eq!(ids(&page), vec![3, 2, 1]);
    }

    // PF-09: a message published between two cursor pages is newer than the cursor and never repeats on the older page, while a fresh read sees it.
    #[test]
    fn concurrent_publication_does_not_repeat_on_older_pages() {
        let feed = store();
        for m in acceptance() {
            feed.insert((*m).clone()).unwrap();
        }
        let first = select(feed.snapshot().unwrap(), &ReadRequest::latest(2), &wide()).unwrap();
        feed.insert(message(4, 200, "newer")).unwrap();
        let next = select(
            feed.snapshot().unwrap(),
            &ReadRequest::latest(2).after(&first.messages[1]),
            &wide(),
        )
        .unwrap();
        assert_eq!(ids(&next), vec![1]);
        let fresh = select(feed.snapshot().unwrap(), &ReadRequest::latest(2), &wide()).unwrap();
        assert_eq!(ids(&fresh), vec![4, 3]);
        // A message withdrawn between pages simply disappears from the later page.
        feed.withdraw(&[1; 32]).unwrap();
        assert!(
            select(
                feed.snapshot().unwrap(),
                &ReadRequest::latest(2).after(&first.messages[1]),
                &wide()
            )
            .unwrap()
            .messages
            .is_empty()
        );
    }
}
