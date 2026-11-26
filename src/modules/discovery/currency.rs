//! When a verified record is current, and which records of one key are the latest (CR2SE Discovery sections 5 and 8).
//!
//! Callers: the indexer when accepting and answering, and the requester's local checks. A record is current at `now` when
//! `issuedAt <= now + skew`, `expiresAt > now` and `expiresAt - issuedAt <= lifetime`; overflowing arithmetic makes it not
//! current rather than wrapping into a valid time. Within one record key the greatest `(sequence, issuedAt)` wins; records tied
//! at that version with different IDs are an equivocation and are all kept, ordered by record ID, so nobody silently picks one.
use super::{
    codec::{Record, RecordKey},
    terms::Terms,
};
use std::collections::BTreeMap;

/// The time bounds a record must satisfy: the selected offering's, or a requester's own stricter ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// Greatest accepted lead of `issuedAt` over `now`, in seconds.
    pub maximum_clock_skew_seconds: u64,
    /// Longest accepted `expiresAt - issuedAt`, in seconds.
    pub maximum_record_lifetime_seconds: u64,
}

impl From<&Terms> for Window {
    /// The window advertised by an offering.
    fn from(terms: &Terms) -> Self {
        Self {
            maximum_clock_skew_seconds: terms.maximum_clock_skew_seconds,
            maximum_record_lifetime_seconds: terms.maximum_record_lifetime_seconds,
        }
    }
}

impl Window {
    /// Whether `record` is current at local time `now` (Unix seconds).
    pub fn is_current(&self, record: &Record, now: u64) -> bool {
        let claim = record.claim();
        let Some(latest_issue) = now.checked_add(self.maximum_clock_skew_seconds) else {
            return false;
        };
        // A verified record always has issuedAt < expiresAt, so the subtraction cannot underflow; it is checked anyway.
        let lifetime_fits = claim
            .expires_at
            .checked_sub(claim.issued_at)
            .is_some_and(|lifetime| lifetime <= self.maximum_record_lifetime_seconds);
        claim.issued_at <= latest_issue && claim.expires_at > now && lifetime_fits
    }
}

/// The latest current records of every key among `records`: for each key, every distinct record at the greatest
/// `(sequence, issuedAt)`, ordered by record ID. Records that are not current at `now` are ignored, so an expired newer record
/// lets an older current one stand. Exact duplicates (same record ID) count once.
pub fn latest<'a>(
    records: impl IntoIterator<Item = &'a Record>,
    window: Window,
    now: u64,
) -> BTreeMap<RecordKey, Vec<&'a Record>> {
    tracing::trace!("Selecting the latest current Discovery records per key");
    let mut groups: BTreeMap<RecordKey, Vec<&'a Record>> = BTreeMap::new();
    for record in records.into_iter().filter(|r| window.is_current(r, now)) {
        let group = groups.entry(record.key()).or_default();
        match group
            .first()
            .map(|first| first.version().cmp(&record.version()))
        {
            Some(std::cmp::Ordering::Greater) => {}
            Some(std::cmp::Ordering::Less) | None => *group = vec![record],
            Some(std::cmp::Ordering::Equal) => {
                if !group.iter().any(|r| r.id() == record.id()) {
                    group.push(record);
                }
            }
        }
    }
    for group in groups.values_mut() {
        group.sort_by_key(|r| r.id());
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::discovery::codec::record::tests::{address, share, signer, trust};
    use crate::modules::discovery::codec::{ShareId, record::Body};
    use crate::modules::identity::api::IdentityId;

    // The DI fixture window: skew 5, lifetime 200.
    const WINDOW: Window = Window {
        maximum_clock_skew_seconds: 5,
        maximum_record_lifetime_seconds: 200,
    };

    // DI-04: the four boundary cases at time 1000 with skew 5 and lifetime 200.
    #[test]
    fn currency_boundaries_are_exact() {
        let a = signer(1);
        for (issued, expires, expected) in [
            (1005, 1100, true),
            (1006, 1100, false),
            (990, 1000, false),
            (990, 1191, false),
            (990, 1190, true),
        ] {
            let record = address(&a, 1, issued, expires);
            assert_eq!(
                WINDOW.is_current(&record, 1000),
                expected,
                "{issued} {expires}"
            );
        }
    }

    // DI-04: an overflowing `now + skew` never wraps into a valid time.
    #[test]
    fn overflowing_time_arithmetic_is_not_current() {
        let record = address(&signer(1), 1, 990, 1100);
        let wide = Window {
            maximum_clock_skew_seconds: u64::MAX,
            maximum_record_lifetime_seconds: u64::MAX,
        };
        assert!(!wide.is_current(&record, 1000));
        assert!(
            Window {
                maximum_clock_skew_seconds: 0,
                ..wide
            }
            .is_current(&record, 1000)
        );
    }

    // DI-07: sequence wins over issue time, issue time breaks a sequence tie, and different records tied at the top are all kept
    // in record-ID order.
    #[test]
    fn the_latest_version_wins_and_ties_are_kept() {
        let a = signer(1);
        let old = address(&a, 1, 999, 1100);
        let mid = address(&a, 2, 990, 1100);
        let top = address(&a, 2, 995, 1100);
        let picked = latest([&old, &mid, &top], WINDOW, 1000);
        assert_eq!(picked[&old.key()], vec![&top]);
        // A second, different record at the same top version is an equivocation.
        let twin = crate::modules::discovery::codec::Record::sign(
            &a,
            crate::modules::discovery::codec::Claim {
                sequence: 2,
                issued_at: 995,
                expires_at: 1099,
                body: top.claim().body.clone(),
            },
        )
        .unwrap();
        let picked = latest([&top, &old, &twin, &top], WINDOW, 1000);
        let mut expected = vec![&top, &twin];
        expected.sort_by_key(|r| r.id());
        assert_eq!(picked[&top.key()], expected);
    }

    // Records of different keys are independent, and records that are not current never become the latest.
    #[test]
    fn keys_are_independent_and_expired_records_are_ignored() {
        let (h, e) = (signer(1), signer(2));
        let s1 = share(&h, ShareId([1; 32]), 5, 990, true);
        let s2 = share(&h, ShareId([2; 32]), 1, 990, false);
        let t = trust(&e, IdentityId([3; 32]), 1, 990, 0);
        let expired = address(&h, 9, 800, 900);
        let picked = latest([&s1, &s2, &t, &expired], WINDOW, 1000);
        assert_eq!(picked.len(), 3);
        assert!(matches!(
            picked[&s2.key()][0].claim().body,
            Body::Share {
                available: false,
                ..
            }
        ));
        assert!(!picked.contains_key(&expired.key()));
    }
}
