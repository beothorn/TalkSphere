// Group and page helper tests: complete groups only, the result-limit rejection and the immediate `more` rule.
use super::*;

// Records stand in for groups of plain items here: candidates are grouped values whose item is themselves.
fn candidate(n: u8) -> Candidate {
    Candidate {
        identity: IdentityId([n; 32]),
        address_record: vec![n],
    }
}

// Groups are concatenated while they fit, a group that does not fit ends the answer, and an oversized first group is refused.
#[test]
fn only_complete_groups_are_returned() {
    let groups = || {
        vec![
            vec![candidate(1), candidate(2)],
            vec![candidate(3)],
            vec![candidate(4)],
        ]
    };
    assert_eq!(whole(groups(), 4).unwrap().len(), 4);
    assert_eq!(whole(groups(), 3).unwrap().len(), 3);
    assert_eq!(whole(groups(), 2).unwrap().len(), 2);
    assert_eq!(whole(groups(), 1), Err(Error::Limit));
    assert_eq!(whole(Vec::<Vec<Candidate>>::new(), 1), Ok(vec![]));
    // Empty groups are skipped and never count as the first group.
    assert_eq!(whole(vec![vec![], vec![candidate(5)]], 1).unwrap().len(), 1);
}

// A page takes at most `limit` items and reports whether another item followed it.
#[test]
fn pages_report_a_following_item() {
    assert_eq!(page(1..=3, 2), (vec![1, 2], true));
    assert_eq!(page(1..=2, 2), (vec![1, 2], false));
    assert_eq!(page(0..0, 2), (vec![], false));
}
