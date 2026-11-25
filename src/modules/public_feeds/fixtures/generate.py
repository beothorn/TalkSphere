"""Regenerate vectors.json independently of TalkSphere's Rust code.

Uses PyNaCl (libsodium) for Ed25519 and Python's hashlib. The canonical byte layouts are written out
here from sections 4 and 5 of the Public Feeds specification, not copied from any Rust code. Vector `pf01`
must equal the specification's own published bytes, hash and signature (the generator asserts it).
Run from this directory: python3 generate.py
"""
import hashlib
import json

from nacl.signing import SigningKey

MESSAGE_PREFIX = b"CR2SE-OPEN-SOCIAL-MESSAGE-V1"
ATTACHMENT_PREFIX = b"CR2SE-OPEN-SOCIAL-ATTACHMENT-V1"
SIGNATURE_PREFIX = b"CR2SE-OPEN-SOCIAL-SIGNATURE-V1"
SPEC_SEED = bytes.fromhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")


def u32(n):
    return n.to_bytes(4, "big")


def u64(n):
    return n.to_bytes(8, "big")


def text(s):
    data = s.encode("utf-8")
    return u64(len(data)) + data


def optional(s):
    return b"\x00" if s is None else b"\x01" + text(s)


def attachment(media, name, alt, data):
    return (ATTACHMENT_PREFIX + text(media) + optional(name) + optional(alt)
            + u64(len(data)) + hashlib.sha256(data).digest() + data)


def message(message_id, publisher_id, published_at, body, attachments):
    return (MESSAGE_PREFIX + message_id + publisher_id + u64(published_at) + text(body)
            + u32(len(attachments)) + b"".join(attachment(*a) for a in attachments))


def cr2se_id(public):
    return hashlib.sha256(b"\x01\x01" + public).digest()


def vector(key, publisher_id, message_id, published_at, body, attachments):
    canonical = message(message_id, publisher_id, published_at, body, attachments)
    digest = hashlib.sha256(canonical).digest()
    signature = key.sign(SIGNATURE_PREFIX + digest).signature
    return {
        "publishedAt": published_at,
        "body": body,
        "attachments": [
            {"mediaType": m, "fileName": n, "altText": a, "data": d.hex()} for m, n, a, d in attachments
        ],
        "canonicalBytes": canonical.hex(),
        "messageHash": digest.hex(),
        "publisherSignature": signature.hex(),
    }


key = SigningKey(SPEC_SEED)
public = bytes(key.verify_key)
publisher_id = cr2se_id(public)
message_id = bytes(range(32))

pf01 = vector(key, publisher_id, message_id, 0, "hi", [])
# The specification's own published values; the generator refuses to run if they ever differ.
assert public.hex() == "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
assert publisher_id.hex() == "c15712089820d9be130963d9c25b411f8801a3d62ab7d5f547437e21e6fbbedb"
assert pf01["messageHash"] == "53f92cbe295e2b5ee4d3748868a70088f7d69b090e89483811badd30c43eab8a"
assert pf01["publisherSignature"] == (
    "43e0c543653248e742ab29ff23c58a36e95af41487e459382551850a2f29733a"
    "911c9dc95c19a05b161c6b6b8f4527ef76ad6cfd135b7f34c6f9353dcba2e606")

two = [
    ("image/png", "a.png", None, b"\x00\x01\x02"),
    ("text/plain", "", "caption é", b"abc"),
]
body = "héllo ✓"
pf02 = vector(key, publisher_id, message_id, 1788134400, body, two)
reordered = vector(key, publisher_id, message_id, 1788134400, body, [two[1], two[0]])
absent_name = vector(key, publisher_id, message_id, 5, "x", [("image/png", None, None, b"z")])
empty_name = vector(key, publisher_id, message_id, 5, "x", [("image/png", "", None, b"z")])
altered_alt = vector(key, publisher_id, message_id, 1788134400, body,
                     [two[0], ("text/plain", "", "caption e", b"abc")])

# The legacy fixture derived the ID from SHA-256(publicKey) alone; its signature is valid for those
# bytes but a reader must reject the identity.
legacy_id = hashlib.sha256(public).digest()
legacy = vector(key, legacy_id, message_id, 0, "hi", [])
legacy["publisherId"] = legacy_id.hex()

out = {
    "source": "https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/README.md",
    "generator": "PyNaCl, Python hashlib",
    "publisher": {"seed": SPEC_SEED.hex(), "publicKey": public.hex(), "id": publisher_id.hex()},
    "messageId": message_id.hex(),
    "pf01": pf01,
    "pf02": pf02,
    "pf02Reordered": reordered,
    "pf02AlteredAlt": altered_alt,
    "absentFileName": absent_name,
    "emptyFileName": empty_name,
    "legacyIdentity": legacy,
}
with open("vectors.json", "w") as handle:
    json.dump(out, handle, indent=2)
    handle.write("\n")
