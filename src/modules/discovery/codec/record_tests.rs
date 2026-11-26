// Record codec tests: the pinned and independent vectors (DI-01) and every structural, identity and signature rejection (DI-03).
use super::*;
use crate::modules::{
    discovery::codec::endpoint::Address,
    hosted_publications::signing::tests::{VectorPublisher, Vectors},
    messaging::file_io::hex,
};

/// A deterministic real Ed25519 signer from a one-byte seed pattern.
pub(crate) fn signer(seed: u8) -> VectorPublisher {
    VectorPublisher::from_seed([seed; 32])
}

/// A signed address record with one IPv4 endpoint whose last byte and port derive from `sequence`.
pub(crate) fn address(
    signer: &dyn Signer,
    sequence: u64,
    issued_at: u64,
    expires_at: u64,
) -> Record {
    let endpoint = Endpoint::new(
        Address::Ipv4([192, 0, 2, sequence as u8]),
        8000 + sequence as u16,
    )
    .unwrap();
    Record::sign(
        signer,
        Claim {
            sequence,
            issued_at,
            expires_at,
            body: Body::Address(vec![endpoint]),
        },
    )
    .unwrap()
}

/// A signed share record.
pub(crate) fn share(
    signer: &dyn Signer,
    share_id: ShareId,
    sequence: u64,
    issued_at: u64,
    available: bool,
) -> Record {
    Record::sign(
        signer,
        Claim {
            sequence,
            issued_at,
            expires_at: 1100,
            body: Body::Share {
                share_id,
                available,
            },
        },
    )
    .unwrap()
}

/// A signed trust record.
pub(crate) fn trust(
    signer: &dyn Signer,
    subject: IdentityId,
    sequence: u64,
    issued_at: u64,
    score: u32,
) -> Record {
    Record::sign(
        signer,
        Claim {
            sequence,
            issued_at,
            expires_at: 1100,
            body: Body::Trust { subject, score },
        },
    )
    .unwrap()
}

// The vector file of this module, parsed with the shared `label: hex` reader.
fn vectors() -> Vectors {
    Vectors::parse(include_str!("../fixtures/vectors.md"))
}

// DI-01: the pinned address vector's signing bytes, record ID and signature are reproduced exactly, and the record ID hashes the
// signing bytes without the signature.
#[test]
fn the_address_vector_is_exact() {
    let v = vectors();
    let publisher = VectorPublisher::new();
    let record = Record::sign(
        &publisher,
        Claim {
            sequence: 1,
            issued_at: 1_700_000_000,
            expires_at: 1_700_003_600,
            body: Body::Address(vec![
                Endpoint::new(Address::Ipv4([192, 0, 2, 1]), 8042).unwrap(),
            ]),
        },
    )
    .unwrap();
    assert_eq!(record.signing_bytes(), v.bytes("address", "signing"));
    assert_eq!(record.id().0.to_vec(), v.bytes("address", "recordId"));
    assert_eq!(
        &record.bytes()[record.signing_bytes().len()..],
        v.bytes("address", "signature")
    );
    let mut encoded = v.bytes("address", "signing");
    encoded.extend(v.bytes("address", "signature"));
    let decoded = Record::decode(&encoded, 16).unwrap();
    assert_eq!(decoded, record);
    assert_eq!(
        hex(&decoded.signer().0),
        "c15712089820d9be130963d9c25b411f8801a3d62ab7d5f547437e21e6fbbedb"
    );
    assert_eq!(decoded.key(), RecordKey::Address(decoded.signer()));
}

// DI-01 for share and trust records: independently computed bytes, IDs and signatures, with each kind's own domain prefix and
// big-endian fields.
#[test]
fn the_share_and_trust_vectors_are_exact() {
    let v = vectors();
    let publisher = VectorPublisher::new();
    let share_id = ShareId(v.bytes("keys", "shareId").try_into().unwrap());
    let share = share(&publisher, share_id, 3, 990, true);
    assert_eq!(share.signing_bytes(), v.bytes("share", "signing"));
    assert_eq!(share.id().0.to_vec(), v.bytes("share", "recordId"));
    assert!(share.signing_bytes().starts_with(SHARE_DOMAIN));
    assert_eq!(
        share.bytes()[share.bytes().len() - 64..],
        v.bytes("share", "signature")
    );
    let subject = IdentityId(v.bytes("keys", "subjectId").try_into().unwrap());
    let trust = trust(&publisher, subject, 4, 990, 750_000_000);
    assert_eq!(trust.signing_bytes(), v.bytes("trust", "signing"));
    assert_eq!(trust.id().0.to_vec(), v.bytes("trust", "recordId"));
    assert!(trust.signing_bytes().starts_with(TRUST_DOMAIN));
    assert_eq!(trust.key(), RecordKey::Trust(publisher.identity(), subject));
    for record in [&share, &trust] {
        assert_eq!(Record::decode(record.bytes(), 1).as_ref(), Ok(record));
    }
}

// DI-03: a wrong signer, any modified signed byte, a bad signature, truncation, an invalid share byte, a score above one
// billion, `issuedAt >= expiresAt` and an unknown domain are all rejected.
#[test]
fn invalid_records_are_rejected() {
    let a = signer(1);
    let b = signer(2);
    let good = trust(&a, b.identity(), 1, 990, 5);
    let reject = |bytes: &[u8]| assert_eq!(Record::decode(bytes, 16), Err(Error::Invalid));
    // Every single-byte change of the signed part or the signature is detected.
    for index in [0, 30, 60, 100, 130, good.bytes().len() - 1] {
        let mut bytes = good.bytes().to_vec();
        bytes[index] ^= 1;
        reject(&bytes);
    }
    // The public key of another identity does not derive the claimed signer ID.
    let mut wrong_key = good.bytes().to_vec();
    let offset = TRUST_DOMAIN.len() + 32;
    wrong_key[offset..offset + 32].copy_from_slice(&b.public_key());
    reject(&wrong_key);
    // Truncated, extended and empty input.
    reject(&good.bytes()[..good.bytes().len() - 1]);
    reject(&[good.bytes(), &[0]].concat());
    reject(&[]);
    // Re-signed bodies that break a rule: share byte 2 and score 1000000001.
    let resign = |signing: Vec<u8>| {
        let mut bytes = signing.clone();
        bytes.extend(a.sign(&signing).unwrap().0);
        bytes
    };
    let mut share_two = share(&a, ShareId([3; 32]), 1, 990, true)
        .signing_bytes()
        .to_vec();
    *share_two.last_mut().unwrap() = 2;
    reject(&resign(share_two));
    let mut score = good.signing_bytes().to_vec();
    let at = score.len() - 4;
    score[at..].copy_from_slice(&(MAXIMUM_SCORE + 1).to_be_bytes());
    reject(&resign(score));
    // An unknown domain separator.
    let mut domain = good.signing_bytes().to_vec();
    domain[16] = b'X';
    reject(&resign(domain));
    // issuedAt equal to expiresAt (CR2SE bugs/0013) and later than it.
    for (issued, expires) in [(1100, 1100), (1101, 1100)] {
        let claim = Claim {
            sequence: 1,
            issued_at: issued,
            expires_at: expires,
            body: Body::Trust {
                subject: b.identity(),
                score: 1,
            },
        };
        assert_eq!(Record::sign(&a, claim.clone()), Err(Error::Invalid));
        let signing = signing_bytes(a.identity(), &a.public_key(), &claim).unwrap();
        reject(&resign(signing));
    }
}

// DI-03: the score bounds 0 and 1000000000 are both valid, and zero is a statement distinct from no record.
#[test]
fn trust_score_bounds_are_valid() {
    let a = signer(1);
    for score in [0, MAXIMUM_SCORE] {
        let record = trust(&a, IdentityId([7; 32]), 1, 990, score);
        assert!(matches!(record.claim().body, Body::Trust { score: s, .. } if s == score));
    }
}

// DI-02 inside records: endpoints must be unique, canonically ordered and within the caller's endpoint limit.
#[test]
fn address_endpoint_sets_are_validated() {
    let a = signer(4);
    let endpoints = vec![
        Endpoint::new(Address::Dns("b.example".into()), 2).unwrap(),
        Endpoint::new(Address::Ipv4([10, 0, 0, 1]), 1).unwrap(),
    ];
    let record = Record::sign(
        &a,
        Claim {
            sequence: 1,
            issued_at: 990,
            expires_at: 1100,
            body: Body::Address(endpoints.clone()),
        },
    )
    .unwrap();
    // Signing sorts the set; the decoded record holds it in canonical order.
    let Body::Address(decoded) = &record.claim().body else {
        panic!("an address record")
    };
    assert_eq!(decoded, &vec![endpoints[1].clone(), endpoints[0].clone()]);
    assert_eq!(Record::decode(record.bytes(), 1), Err(Error::Invalid));
    assert!(Record::decode(record.bytes(), 2).is_ok());
    let duplicate = Claim {
        sequence: 1,
        issued_at: 990,
        expires_at: 1100,
        body: Body::Address(vec![endpoints[0].clone(), endpoints[0].clone()]),
    };
    assert_eq!(Record::sign(&a, duplicate), Err(Error::Invalid));
    // A validly signed but unsorted set is rejected: swap the two canonical endpoints and re-sign.
    let signing = record.signing_bytes().to_vec();
    let start = ADDRESS_DOMAIN.len() + 64 + 24 + 2;
    let first = endpoints[1].canonical();
    let second = endpoints[0].canonical();
    let mut swapped = signing[..start].to_vec();
    swapped.extend(&second);
    swapped.extend(&first);
    let mut bytes = swapped.clone();
    bytes.extend(a.sign(&swapped).unwrap().0);
    assert_eq!(Record::decode(&bytes, 16), Err(Error::Invalid));
    assert_eq!(
        Record::sign(
            &a,
            Claim {
                sequence: 1,
                issued_at: 990,
                expires_at: 1100,
                body: Body::Address(vec![]),
            }
        ),
        Err(Error::Invalid)
    );
}
