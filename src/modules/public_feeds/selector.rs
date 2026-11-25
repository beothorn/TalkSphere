//! The read request: selector, exclusive cursor and limit (specification sections 7 and 9).
//!
//! Callers: the read service's provider and requester, and the page selection. A request is built from its logical fields and validated against the
//! offering's `maximumResults` before any work, price agreement or charge. The selector decides the time range; the cursor, applied second, asks for strictly older
//! messages by the pair `(publishedAt, messageId)` in newest-first order, with message IDs compared as unsigned bytes.
use super::{error::Error, message::Message};

/// The time range a read considers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selector {
    /// No time bound.
    Latest,
    /// Messages published at or after `from_inclusive`.
    Since {
        /// The inclusive lower bound in Unix seconds.
        from_inclusive: u64,
    },
    /// Messages with `from_inclusive <= publishedAt < to_exclusive`.
    Interval {
        /// The inclusive lower bound in Unix seconds.
        from_inclusive: u64,
        /// The exclusive upper bound in Unix seconds.
        to_exclusive: u64,
    },
}

impl Selector {
    /// The wire name: `latest`, `since` or `interval`.
    pub fn name(&self) -> &'static str {
        tracing::trace!("Reading the selector name");
        match self {
            Self::Latest => "latest",
            Self::Since { .. } => "since",
            Self::Interval { .. } => "interval",
        }
    }

    /// Whether a message published at `published_at` is inside the range.
    pub fn matches(&self, published_at: u64) -> bool {
        match self {
            Self::Latest => true,
            Self::Since { from_inclusive } => published_at >= *from_inclusive,
            Self::Interval {
                from_inclusive,
                to_exclusive,
            } => published_at >= *from_inclusive && published_at < *to_exclusive,
        }
    }
}

/// The exclusive older-page cursor: the ordering pair of the last message already received.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// `beforePublishedAt`.
    pub before_published_at: u64,
    /// `beforeMessageId`.
    pub before_message_id: [u8; 32],
}

impl Cursor {
    /// The cursor that continues after `message`: its own ordering pair.
    pub fn after(message: &Message) -> Self {
        tracing::trace!("Building a cursor after a message");
        Self {
            before_published_at: message.content.published_at,
            before_message_id: message.content.message_id,
        }
    }

    /// Whether a message is strictly older than the cursor in newest-first order, comparing `(publishedAt, messageId)` with unsigned byte order.
    pub fn admits(&self, published_at: u64, message_id: &[u8; 32]) -> bool {
        (published_at, message_id) < (self.before_published_at, &self.before_message_id)
    }
}

/// A validated `read` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadRequest {
    /// The time range.
    pub selector: Selector,
    /// The optional exclusive cursor.
    pub cursor: Option<Cursor>,
    /// The most messages wanted, from 1.
    pub limit: u32,
}

impl ReadRequest {
    /// A `latest` read of at most `limit` messages.
    pub fn latest(limit: u32) -> Self {
        tracing::trace!("Building a latest read request");
        Self {
            selector: Selector::Latest,
            cursor: None,
            limit,
        }
    }

    /// The same request continued after `message`.
    pub fn after(mut self, message: &Message) -> Self {
        tracing::trace!("Continuing a read request after a message");
        self.cursor = Some(Cursor::after(message));
        self
    }

    /// Build a request from its logical fields exactly as received, enforcing the conditional-field rules.
    /// # Errors
    /// `Unsupported` for an unknown selector; `Invalid` for a bound used with the wrong selector or missing, an interval with `from >= to`, a cursor with only one field
    /// or a cursor ID that is not exactly 32 bytes.
    pub fn from_parts(
        selector: &str,
        from_inclusive: Option<u64>,
        to_exclusive: Option<u64>,
        before_published_at: Option<u64>,
        before_message_id: Option<&[u8]>,
        limit: u32,
    ) -> Result<Self, Error> {
        tracing::trace!("Validating the fields of a read request");
        let selector = match (selector, from_inclusive, to_exclusive) {
            ("latest", None, None) => Selector::Latest,
            ("since", Some(from_inclusive), None) => Selector::Since { from_inclusive },
            ("interval", Some(from_inclusive), Some(to_exclusive))
                if from_inclusive < to_exclusive =>
            {
                Selector::Interval {
                    from_inclusive,
                    to_exclusive,
                }
            }
            ("latest" | "since" | "interval", _, _) => return Err(Error::Invalid),
            _ => return Err(Error::Unsupported),
        };
        let cursor = match (before_published_at, before_message_id) {
            (None, None) => None,
            (Some(before_published_at), Some(id)) => Some(Cursor {
                before_published_at,
                before_message_id: id.try_into().map_err(|_| Error::Invalid)?,
            }),
            _ => return Err(Error::Invalid),
        };
        Ok(Self {
            selector,
            cursor,
            limit,
        })
    }

    /// Check the limit against the offering: from 1 to `maximum_results`.
    /// # Errors
    /// `Invalid` for a zero limit or a limit above the offering's maximum.
    pub fn check_limit(&self, maximum_results: u32) -> Result<(), Error> {
        tracing::trace!("Checking a read limit against the offering");
        if self.limit == 0 || self.limit > maximum_results {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::public_feeds::store::tests::message;

    fn parts(selector: &str, from: Option<u64>, to: Option<u64>) -> Result<ReadRequest, Error> {
        ReadRequest::from_parts(selector, from, to, None, None, 2)
    }

    // PF-06/PF-07: the three selectors accept exactly their own fields.
    #[test]
    fn selectors_require_exactly_their_fields() {
        assert_eq!(
            parts("latest", None, None).unwrap().selector,
            Selector::Latest
        );
        assert_eq!(
            parts("since", Some(101), None).unwrap().selector,
            Selector::Since {
                from_inclusive: 101
            }
        );
        assert_eq!(
            parts("interval", Some(100), Some(101)).unwrap().selector,
            Selector::Interval {
                from_inclusive: 100,
                to_exclusive: 101
            }
        );
        for (name, from, to) in [
            ("latest", Some(1), None),
            ("latest", None, Some(1)),
            ("latest", Some(1), Some(2)),
            ("since", None, None),
            ("since", Some(1), Some(2)),
            ("since", None, Some(2)),
            ("interval", None, Some(2)),
            ("interval", Some(1), None),
            ("interval", None, None),
            ("interval", Some(5), Some(5)),
            ("interval", Some(6), Some(5)),
        ] {
            assert_eq!(
                parts(name, from, to),
                Err(Error::Invalid),
                "{name} {from:?} {to:?}"
            );
        }
        for unknown in ["", "Latest", "oldest", "interval "] {
            assert_eq!(parts(unknown, None, None), Err(Error::Unsupported));
        }
    }

    // PF-07: the cursor is both fields or none, and its ID is exactly 32 bytes.
    #[test]
    fn cursors_are_paired_and_exact() {
        let ok =
            ReadRequest::from_parts("latest", None, None, Some(100), Some(&[2; 32]), 2).unwrap();
        assert_eq!(
            ok.cursor,
            Some(Cursor {
                before_published_at: 100,
                before_message_id: [2; 32]
            })
        );
        for (at, id) in [
            (Some(1), None),
            (None, Some(&[1u8; 32][..])),
            (Some(1), Some(&[1u8; 31][..])),
            (Some(1), Some(&[1u8; 33][..])),
            (Some(1), Some(&[][..])),
        ] {
            assert_eq!(
                ReadRequest::from_parts("latest", None, None, at, id, 1),
                Err(Error::Invalid)
            );
        }
    }

    // PF-07: limits of 0 and above the offering maximum are invalid; 1 and the maximum are valid.
    #[test]
    fn limits_are_bounded_by_the_offering() {
        let request = |limit| ReadRequest::latest(limit);
        assert_eq!(request(0).check_limit(10), Err(Error::Invalid));
        assert_eq!(request(11).check_limit(10), Err(Error::Invalid));
        assert_eq!(request(1).check_limit(10), Ok(()));
        assert_eq!(request(10).check_limit(10), Ok(()));
        assert_eq!(request(u32::MAX).check_limit(u32::MAX), Ok(()));
    }

    // PF-06: since is inclusive and an interval is half open, so a boundary second belongs to exactly one of two adjacent intervals.
    #[test]
    fn boundaries_are_half_open() {
        let interval = |from, to| Selector::Interval {
            from_inclusive: from,
            to_exclusive: to,
        };
        assert!(
            Selector::Since {
                from_inclusive: 101
            }
            .matches(101)
        );
        assert!(
            !Selector::Since {
                from_inclusive: 101
            }
            .matches(100)
        );
        assert!(interval(100, 101).matches(100) && !interval(100, 101).matches(101));
        assert!(!interval(101, 102).matches(100) && interval(101, 102).matches(101));
        assert!(Selector::Latest.matches(0) && Selector::Latest.matches(u64::MAX));
        assert!(
            interval(0, u64::MAX).matches(u64::MAX - 1) && !interval(0, u64::MAX).matches(u64::MAX)
        );
        assert_eq!(
            (
                Selector::Latest.name(),
                Selector::Since { from_inclusive: 0 }.name(),
                interval(0, 1).name()
            ),
            ("latest", "since", "interval")
        );
    }

    // PF-05: a cursor admits only strictly older pairs; equal times compare by unsigned message ID and the cursor message itself is excluded.
    #[test]
    fn cursors_are_exclusive_in_newest_first_order() {
        let cursor = Cursor {
            before_published_at: 100,
            before_message_id: [2; 32],
        };
        assert!(cursor.admits(100, &[1; 32]));
        assert!(!cursor.admits(100, &[2; 32]));
        assert!(!cursor.admits(100, &[3; 32]));
        assert!(!cursor.admits(101, &[0; 32]));
        assert!(cursor.admits(99, &[255; 32]));
        // Unsigned byte comparison: 0x80 is larger than 0x7f, not smaller as a signed byte would be.
        let high = Cursor {
            before_published_at: 5,
            before_message_id: [0x80; 32],
        };
        assert!(high.admits(5, &[0x7f; 32]) && !high.admits(5, &[0xff; 32]));
        let m = message(7, 33, "x");
        assert_eq!(
            Cursor::after(&m),
            Cursor {
                before_published_at: 33,
                before_message_id: [7; 32]
            }
        );
        assert_eq!(
            ReadRequest::latest(3).after(&m).cursor,
            Some(Cursor::after(&m))
        );
    }
}
