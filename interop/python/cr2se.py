"""An independent CR2SE codec written from the specification text alone.

Sources (https://github.com/beothorn/CR2SE): Transport section 5 (handshake, key derivation, protected frames) and its
test vectors; Cryptography (identity, Ed25519, generic identity encryption) and its fixed vector; Discovery section 5
(address records); Public Feeds section 5 (canonical message bytes); Public File Sharing section 6 (canonical manifest);
Peer Protocol's shared binding and encoding vectors. It uses only the Python standard library and `cryptography`, and
nothing here was derived from TalkSphere's Rust source.
"""
import hashlib
import hmac
import struct

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives import serialization

RAW = serialization.Encoding.Raw
RAW_PUBLIC = serialization.PublicFormat.Raw


def sha256(data: bytes) -> bytes:
    return hashlib.sha256(data).digest()


# ---------------------------------------------------------------- Cryptography

def ed25519_public(seed: bytes) -> bytes:
    return Ed25519PrivateKey.from_private_bytes(seed).public_key().public_bytes(RAW, RAW_PUBLIC)


def ed25519_sign(seed: bytes, message: bytes) -> bytes:
    return Ed25519PrivateKey.from_private_bytes(seed).sign(message)


def cr2se_id(public_key: bytes) -> bytes:
    """SHA-256(0x01 || 0x01 || ed25519PublicKey)."""
    return sha256(b"\x01\x01" + public_key)


def x25519_public(private: bytes) -> bytes:
    return X25519PrivateKey.from_private_bytes(private).public_key().public_bytes(RAW, RAW_PUBLIC)


def x25519_shared(private: bytes, peer_public: bytes) -> bytes:
    return X25519PrivateKey.from_private_bytes(private).exchange(X25519PublicKey.from_public_bytes(peer_public))


def hkdf_extract(salt: bytes, ikm: bytes) -> bytes:
    return hmac.new(salt, ikm, hashlib.sha256).digest()


def hkdf_expand(prk: bytes, info: bytes, length: int) -> bytes:
    out, block, counter = b"", b"", 1
    while len(out) < length:
        block = hmac.new(prk, block + info + bytes([counter]), hashlib.sha256).digest()
        out += block
        counter += 1
    return out[:length]


def _rotl(value: int, bits: int) -> int:
    return ((value << bits) & 0xFFFFFFFF) | (value >> (32 - bits))


def hchacha20(key: bytes, nonce16: bytes) -> bytes:
    """The HChaCha20 subkey function that turns ChaCha20-Poly1305 into XChaCha20-Poly1305."""
    state = list(struct.unpack("<4I", b"expand 32-byte k")) + list(struct.unpack("<8I", key)) + list(
        struct.unpack("<4I", nonce16)
    )

    def quarter(a, b, c, d):
        state[a] = (state[a] + state[b]) & 0xFFFFFFFF
        state[d] = _rotl(state[d] ^ state[a], 16)
        state[c] = (state[c] + state[d]) & 0xFFFFFFFF
        state[b] = _rotl(state[b] ^ state[c], 12)
        state[a] = (state[a] + state[b]) & 0xFFFFFFFF
        state[d] = _rotl(state[d] ^ state[a], 8)
        state[c] = (state[c] + state[d]) & 0xFFFFFFFF
        state[b] = _rotl(state[b] ^ state[c], 7)

    for _ in range(10):
        quarter(0, 4, 8, 12)
        quarter(1, 5, 9, 13)
        quarter(2, 6, 10, 14)
        quarter(3, 7, 11, 15)
        quarter(0, 5, 10, 15)
        quarter(1, 6, 11, 12)
        quarter(2, 7, 8, 13)
        quarter(3, 4, 9, 14)
    return struct.pack("<8I", *(state[0:4] + state[12:16]))


def xchacha20poly1305_seal(key: bytes, nonce24: bytes, plaintext: bytes, aad: bytes) -> bytes:
    subkey = hchacha20(key, nonce24[:16])
    return ChaCha20Poly1305(subkey).encrypt(b"\x00\x00\x00\x00" + nonce24[16:], plaintext, aad)


def xchacha20poly1305_open(key: bytes, nonce24: bytes, sealed: bytes, aad: bytes) -> bytes:
    subkey = hchacha20(key, nonce24[:16])
    return ChaCha20Poly1305(subkey).decrypt(b"\x00\x00\x00\x00" + nonce24[16:], sealed, aad)


def identity_encrypt(recipient_id, recipient_x25519_public, ephemeral_private, nonce, plaintext):
    """Generic encryption for one identity (Cryptography). Returns (header, sealed, derived key)."""
    ephemeral_public = x25519_public(ephemeral_private)
    shared = x25519_shared(ephemeral_private, recipient_x25519_public)
    context = b"\x01\x01\x01\x01" + recipient_id + recipient_x25519_public + ephemeral_public + nonce
    salt = sha256(b"CR2SE-IDENTITY-ENCRYPTION-SALT-V1" + b"\x00" + context)
    prk = hkdf_extract(salt, shared)
    key = hkdf_expand(prk, b"CR2SE-IDENTITY-ENCRYPTION-KEY-V1" + b"\x00" + context, 32)
    header = context + struct.pack(">Q", len(plaintext) + 16)
    return header, xchacha20poly1305_seal(key, nonce, plaintext, header), key


def identity_decrypt(recipient_x25519_private, obj: bytes) -> bytes:
    header, sealed = obj[:132], obj[132:]
    if header[:4] != b"\x01\x01\x01\x01" or struct.unpack(">Q", header[124:132])[0] != len(sealed):
        raise ValueError("bad header")
    recipient_id, recipient_public = header[4:36], header[36:68]
    ephemeral_public, nonce = header[68:100], header[100:124]
    shared = x25519_shared(recipient_x25519_private, ephemeral_public)
    context = header[:124]
    salt = sha256(b"CR2SE-IDENTITY-ENCRYPTION-SALT-V1" + b"\x00" + context)
    key = hkdf_expand(
        hkdf_extract(salt, shared), b"CR2SE-IDENTITY-ENCRYPTION-KEY-V1" + b"\x00" + context, 32
    )
    return xchacha20poly1305_open(key, nonce, sealed, header)


def encryption_binding_message(x25519_public_key: bytes) -> bytes:
    return b"CR2SE-ENCRYPTION-KEY-V1" + x25519_public_key


# ------------------------------------------------------------------- Transport

def frame_header(frame_type: int, stream: int, length: int, version: int = 1, flags: int = 0) -> bytes:
    return struct.pack(">BBHII", version, frame_type, flags, stream, length)


def hello(ed25519_public_key: bytes, x25519_public_key: bytes, nonce: bytes) -> bytes:
    """100 bytes: version 1, kind 1 (Ed25519), key, kind 1 (X25519), key, 32-byte nonce."""
    return b"\x01\x01\x01" + ed25519_public_key + b"\x01" + x25519_public_key + nonce


def hello_transcript(initiator_hello: bytes, acceptor_hello: bytes) -> bytes:
    return (
        struct.pack(">I", len(initiator_hello)) + initiator_hello
        + struct.pack(">I", len(acceptor_hello)) + acceptor_hello
    )


def auth_message(role: int, transcript: bytes) -> bytes:
    return b"CR2SE-NETWORK-AUTH-V1" + b"\x00" + bytes([role]) + transcript


def session_keys(transcript: bytes, shared_secret: bytes) -> dict:
    salt = sha256(b"CR2SE-NETWORK-KEYS-V1" + b"\x00" + transcript)
    prk = hkdf_extract(salt, shared_secret)
    return {
        "salt": salt,
        "prk": prk,
        "i2a_key": hkdf_expand(prk, b"CR2SE-NETWORK-V1-I2A-KEY", 32),
        "a2i_key": hkdf_expand(prk, b"CR2SE-NETWORK-V1-A2I-KEY", 32),
        "i2a_prefix": hkdf_expand(prk, b"CR2SE-NETWORK-V1-I2A-NONCE", 16),
        "a2i_prefix": hkdf_expand(prk, b"CR2SE-NETWORK-V1-A2I-NONCE", 16),
    }


def protected_frame(key: bytes, prefix: bytes, sequence: int, header: bytes, payload: bytes) -> bytes:
    nonce = prefix + struct.pack(">Q", sequence)
    tag = xchacha20poly1305_seal(key, nonce, b"", header + payload)
    return header + payload + tag


def diagnostic_payload(code: int, reason: bytes) -> bytes:
    """ERROR/CANCEL payload, rejecting a leading BOM and more than 1024 reason bytes."""
    if len(reason) > 1024 or reason.startswith(b"\xef\xbb\xbf"):
        raise ValueError("reason rejected")
    reason.decode("utf-8")
    return struct.pack(">HH", code, len(reason)) + reason


# ----------------------------------------------------------------- Peer Protocol

def control_record(body: bytes) -> bytes:
    return b"\x01" + struct.pack(">I", len(body)) + body


def body_record(body_id: int, offset: int, data: bytes) -> bytes:
    return b"\x02" + struct.pack(">I", 12 + len(data)) + struct.pack(">IQ", body_id, offset) + data


def split_records(stream: bytes, cuts=()):
    """Decode a stream of records however it is cut into DATA pieces."""
    pieces, previous = [], 0
    for cut in sorted(set(cuts)) + [len(stream)]:
        pieces.append(stream[previous:cut])
        previous = cut
    buffer, records = b"", []
    for piece in pieces:
        buffer += piece
        while len(buffer) >= 5:
            length = struct.unpack(">I", buffer[1:5])[0]
            if len(buffer) < 5 + length:
                break
            kind, payload = buffer[0], buffer[5 : 5 + length]
            buffer = buffer[5 + length :]
            if kind == 1:
                records.append(("control", payload))
            elif kind == 2:
                body_id, offset = struct.unpack(">IQ", payload[:12])
                records.append(("body", body_id, offset, payload[12:]))
            else:
                raise ValueError("unknown record kind")
    if buffer:
        raise ValueError("truncated stream")
    return records


# ------------------------------------------------------------ Discovery / Feeds / Files

def endpoint_ipv4(address: bytes, port: int) -> bytes:
    return b"\x00" + struct.pack(">H", len(address)) + address + struct.pack(">H", port)


def address_signing_bytes(identity_id, public_key, sequence, issued_at, expires_at, endpoints) -> bytes:
    return (
        b"CR2SE-DISCOVERY-ADDRESS-V1" + identity_id + public_key
        + struct.pack(">QQQH", sequence, issued_at, expires_at, len(endpoints))
        + b"".join(sorted(endpoints))
    )


def lp(text: str) -> bytes:
    data = text.encode("utf-8")
    return struct.pack(">Q", len(data)) + data


def message_bytes(message_id: bytes, publisher_id: bytes, published_at: int, body: str, attachments=()) -> bytes:
    return (
        b"CR2SE-OPEN-SOCIAL-MESSAGE-V1" + message_id + publisher_id + struct.pack(">Q", published_at)
        + lp(body) + struct.pack(">I", len(attachments)) + b"".join(attachments)
    )


def message_signing_bytes(canonical: bytes) -> bytes:
    return b"CR2SE-OPEN-SOCIAL-SIGNATURE-V1" + sha256(canonical)


def manifest_text(text: str) -> bytes:
    data = text.encode("utf-8")
    return struct.pack(">I", len(data)) + data


def manifest(piece_size: int, files) -> bytes:
    """files: (components, size, piece_hashes, file_hash)."""
    out = b"CR2SEPFS" + b"\x01" + struct.pack(">II", piece_size, len(files))
    for components, size, pieces, file_hash in files:
        out += struct.pack(">I", len(components)) + b"".join(manifest_text(c) for c in components)
        out += struct.pack(">QI", size, len(pieces)) + b"".join(pieces) + file_hash
    return out
