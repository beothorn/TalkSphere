// Piece trees and range proofs against the pinned CR2SE section 23.8 vectors, exhaustive small trees and every proof
// mutation.
use super::*;

// Decode a lowercase hex hash.
fn h(text: &str) -> [u8; 32] {
    let bytes: Vec<u8> = (0..32)
        .map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).unwrap())
        .collect();
    bytes.try_into().unwrap()
}

/// The pinned file `T`: 81 820 bytes whose byte at offset `j` is `j mod 251`.
pub(crate) fn file_t() -> Vec<u8> {
    (0..81_820u32).map(|j| (j % 251) as u8).collect()
}

/// The SHA-256 of each 16 KiB piece of `T`.
pub(crate) fn pieces_t() -> Vec<[u8; 32]> {
    file_t()
        .chunks(16_384)
        .map(|p| hash::sha256(p, p.len()).unwrap())
        .collect()
}

// The pinned piece hashes, roots of the first n leaves and empty root are reproduced, by both the stored tree and the
// one-at-a-time builder.
#[test]
fn roots_match_the_pinned_vectors() {
    let pieces = pieces_t();
    assert_eq!(
        pieces[0],
        h("4348e3b98e8a327b34ced39c1da9e67cdb4cd5e48e4d7960607a3ae403d35f0c")
    );
    assert_eq!(
        pieces[4],
        h("6c44d8e1b0afb9e92bfe48b697e5ea06ca69c2058312f1a65ce07ca13f44aa42")
    );
    let roots = [
        (
            0,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            1,
            "daf1cd40fb80c1e242e5f1ad73650e35b489ca1bdf7ee4d3e69a6cc6509d38ec",
        ),
        (
            2,
            "7fbb2525afe7f239a81b3d116ff846052c82e22471ba8916943ffcfb70b46b07",
        ),
        (
            3,
            "09bc5025cfe6485a5de2f08ea42fac02bfc9a0b34db140a639b874bcb1911d80",
        ),
        (
            5,
            "f0ab92d76cc719e99e292faf8c01ba6b5a0a2f4d272c1443f30b481e1201ab53",
        ),
    ];
    for (n, expected) in roots {
        assert_eq!(Tree::build(&pieces[..n]).root(), h(expected), "tree of {n}");
        let mut root = Root::default();
        pieces[..n].iter().for_each(|p| root.push(p));
        assert_eq!(root.finish(), h(expected), "builder of {n}");
    }
    assert_eq!(empty_root(), h(roots[0].1));
}

// The pinned range proofs of T are produced exactly and verify.
#[test]
fn proofs_match_the_pinned_vectors() {
    let pieces = pieces_t();
    let tree = Tree::build(&pieces);
    let root = tree.root();
    let cases: [(u32, u32, &[&str]); 5] = [
        (
            0,
            1,
            &[
                "058f931b114fe433a44136b05a89515e46807a0b81b8f5074cbeddd8e1209545",
                "7b5030397fb265b4efeed5b2e6566b7ae97f61d2fab45462956b4bc7b10b6ef0",
                "f19666a7cb970b088c77743eaf352bc598a1dff6b140a23452d084da3343409d",
            ],
        ),
        (
            1,
            3,
            &[
                "daf1cd40fb80c1e242e5f1ad73650e35b489ca1bdf7ee4d3e69a6cc6509d38ec",
                "f19666a7cb970b088c77743eaf352bc598a1dff6b140a23452d084da3343409d",
            ],
        ),
        (
            2,
            2,
            &[
                "7fbb2525afe7f239a81b3d116ff846052c82e22471ba8916943ffcfb70b46b07",
                "f19666a7cb970b088c77743eaf352bc598a1dff6b140a23452d084da3343409d",
            ],
        ),
        (
            4,
            1,
            &["de28949b339e4df6e10327d46fdb8977abd4096f2ed86f84201265b1a38e806d"],
        ),
        (0, 5, &[]),
    ];
    for (first, count, expected) in cases {
        let proof = tree.proof(first, count).unwrap();
        assert_eq!(
            proof,
            expected.iter().map(|e| h(e)).collect::<Vec<_>>(),
            "range {first}+{count}"
        );
        let bytes: Vec<u8> = proof.concat();
        let range = &pieces[first as usize..(first + count) as usize];
        assert!(verify(&root, 5, first, range, &bytes));
    }
}

// Every consecutive range of every tree of 1 to 17 leaves verifies, and its proof stays within 2 * ceil(log2 n) hashes.
#[test]
fn every_small_range_verifies() {
    for n in 1..=17u32 {
        let pieces: Vec<[u8; 32]> = (0..n)
            .map(|i| hash::sha256(&i.to_be_bytes(), 4).unwrap())
            .collect();
        let tree = Tree::build(&pieces);
        let root = tree.root();
        let bound = 2 * (u32::BITS - (n - 1).leading_zeros()) as usize;
        for first in 0..n {
            for count in 1..=n - first {
                let proof = tree.proof(first, count).unwrap();
                assert!(
                    proof.len() <= bound,
                    "n {n} range {first}+{count}: {}",
                    proof.len()
                );
                let range = &pieces[first as usize..(first + count) as usize];
                assert!(verify(&root, n, first, range, &proof.concat()));
            }
        }
    }
}

// Mutated proofs, other ranges, wrong pieces and impossible ranges never verify; impossible proof requests are refused.
#[test]
fn bad_proofs_are_refused() {
    let pieces = pieces_t();
    let tree = Tree::build(&pieces);
    let root = tree.root();
    let proof = tree.proof(0, 1).unwrap().concat();
    let one = &pieces[..1];
    let mut flipped = proof.clone();
    flipped[5] ^= 1;
    let swapped = [&proof[32..64], &proof[..32], &proof[64..]].concat();
    for bad in [
        flipped,
        proof[..64].to_vec(),
        [&proof[..], &[0; 32]].concat(),
        swapped,
        proof[..95].to_vec(),
    ] {
        assert!(!verify(&root, 5, 0, one, &bad));
    }
    assert!(
        !verify(&root, 5, 1, one, &proof),
        "a proof of another range"
    );
    assert!(!verify(&root, 5, 0, &pieces[1..2], &proof), "a wrong piece");
    assert!(!verify(&root, 5, 0, &[], &proof));
    assert!(!verify(&root, 5, 4, &pieces[..2], &proof));
    assert_eq!(tree.proof(0, 0), Err(Error::Invalid));
    assert_eq!(tree.proof(4, 2), Err(Error::Invalid));
}

// A tree survives its durable form; a form of the wrong length is refused.
#[test]
fn trees_round_trip_their_durable_form() {
    for n in [0usize, 1, 2, 5, 8, 13] {
        let pieces: Vec<[u8; 32]> = (0..n as u32)
            .map(|i| hash::sha256(&i.to_be_bytes(), 4).unwrap())
            .collect();
        let tree = Tree::build(&pieces);
        let decoded = Tree::decode(&tree.encode(), n as u64).unwrap();
        assert_eq!(decoded, tree);
        assert_eq!(decoded.root(), tree.root());
        assert_eq!(decoded.pieces(), n as u64);
        assert_eq!(
            Tree::decode(&[&tree.encode()[..], &[0]].concat(), n as u64),
            Err(Error::Invalid)
        );
    }
    assert_eq!(Tree::build(&pieces_t()).leaf_at(9), None);
}
