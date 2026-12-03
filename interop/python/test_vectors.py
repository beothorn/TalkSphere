"""Reproduce every published CR2SE vector and every TalkSphere golden fixture with the independent codec.

Run from this directory: `python3 -m unittest -v test_vectors`. The expected values are the specification's own
(https://github.com/beothorn/CR2SE) and the committed files in ../../fixtures/poc.
"""
import base64
import json
import pathlib
import unittest

import cr2se as c

FIXTURES = pathlib.Path(__file__).resolve().parents[2] / "fixtures" / "poc"


def h(text: str) -> bytes:
    return bytes.fromhex("".join(text.split()))


class TransportVectors(unittest.TestCase):
    initiator_seed = h("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    acceptor_seed = h("202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f")
    initiator_x = h("404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f")
    acceptor_x = h("606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f")
    initiator_nonce = h("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f")
    acceptor_nonce = h("a0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebf")

    def test_keys_ids_and_hello(self):
        ipub, apub = c.ed25519_public(self.initiator_seed), c.ed25519_public(self.acceptor_seed)
        self.assertEqual(ipub, h("03a107bff3ce10be1d70dd18e74bc09967e4d6309ba50d5f1ddc8664125531b8"))
        self.assertEqual(apub, h("29acbae141bccaf0b22e1a94d34d0bc7361e526d0bfe12c89794bc9322966dd7"))
        self.assertEqual(c.x25519_public(self.initiator_x), h("79a631eede1bf9c98f12032cdeadd0e7a079398fc786b88cc846ec89af85a51a"))
        self.assertEqual(c.x25519_public(self.acceptor_x), h("675dd574ed7789310b3d2e7681f3790b466c773b1521fecf36577958371ea52f"))
        self.assertEqual(c.cr2se_id(ipub), h("d948a9a847999305be609db39d9ca50b7c93184ec36bdf080f6f46415e19925d"))
        self.assertEqual(c.cr2se_id(apub), h("774504edf47bae28a4f1154bf4516ae74f090ee5b032464586d0c21d24d9b249"))
        ihello = c.hello(ipub, c.x25519_public(self.initiator_x), self.initiator_nonce)
        ahello = c.hello(apub, c.x25519_public(self.acceptor_x), self.acceptor_nonce)
        self.assertEqual(len(ihello), 100)
        self.assertEqual(ihello, h("01010103a107bff3ce10be1d70dd18e74bc09967e4d6309ba50d5f1ddc8664125531b80179a631eede1bf9c98f12032cdeadd0e7a079398fc786b88cc846ec89af85a51a808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f"))
        self.assertEqual(ahello, h("01010129acbae141bccaf0b22e1a94d34d0bc7361e526d0bfe12c89794bc9322966dd701675dd574ed7789310b3d2e7681f3790b466c773b1521fecf36577958371ea52fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebf"))
        transcript = c.hello_transcript(ihello, ahello)
        self.assertEqual(c.sha256(transcript), h("b8179c941632a1945354cafc2eb7b9e892239e2165efdd1c770898e8fa0cbd39"))
        self.assertEqual(
            c.ed25519_sign(self.initiator_seed, c.auth_message(1, transcript)),
            h("ee7fd684c9ffe4be9690028ae6cc95fab3e08a3d0f1c1e011125bfe0f7519360b9f361d495d9d3f76c8b6afd8e9e681f3f7726d02c26bebd952ca62f196b7904"),
        )
        self.assertEqual(
            c.ed25519_sign(self.acceptor_seed, c.auth_message(2, transcript)),
            h("bdfdbe34c927de4efd3e6625f4a58f95f78fa2091dec580aaf52a22e9a39dfe7e46d8cbf83752608d1d4246da4c5b9d68df5d47104ba9ac7a1e58269c1dada01"),
        )

    def test_session_material_and_first_frames(self):
        ihello = c.hello(c.ed25519_public(self.initiator_seed), c.x25519_public(self.initiator_x), self.initiator_nonce)
        ahello = c.hello(c.ed25519_public(self.acceptor_seed), c.x25519_public(self.acceptor_x), self.acceptor_nonce)
        transcript = c.hello_transcript(ihello, ahello)
        shared = c.x25519_shared(self.initiator_x, c.x25519_public(self.acceptor_x))
        self.assertEqual(shared, h("d6fb939511b2381bc8599b4b8edc5968829450dfd7a87aebe78a703cd04cd54e"))
        keys = c.session_keys(transcript, shared)
        self.assertEqual(keys["salt"], h("8aefb9765055e4bd0df062bdfe80308fc8798c984e8de4349fad5ea4012b9bb2"))
        self.assertEqual(keys["prk"], h("02c069957c9eb792641672c5f6ab502061c24d2532f442e2c5ff44246f5e8827"))
        self.assertEqual(keys["i2a_key"], h("c08a898e59badb2806465fa3fe2efcf16ede0f6f55212413a0f583f991d54225"))
        self.assertEqual(keys["a2i_key"], h("f94e68d81bafb537b6b910aae2e65a2b3dc747244309de4ba3d9c1200045a892"))
        self.assertEqual(keys["i2a_prefix"], h("812a8007edee5869f7312364c75b45d1"))
        self.assertEqual(keys["a2i_prefix"], h("7f474199ecdeb802f8b97a725916ece8"))
        payload = h("0001020304050607")
        ping = c.protected_frame(keys["i2a_key"], keys["i2a_prefix"], 0, c.frame_header(3, 0, 8), payload)
        self.assertEqual(ping, h("01030000000000000000000800010203040506072d72a6c440a960b2a6282450f9fb7ac1"))
        pong = c.protected_frame(keys["a2i_key"], keys["a2i_prefix"], 0, c.frame_header(4, 0, 8), payload)
        self.assertEqual(pong, h("01040000000000000000000800010203040506075feb9216750a6618af80f39b7f813ea6"))

    def test_diagnostic_reasons(self):
        accepted = {
            b"": "00010000",
            b"\x61\xef\xbb\xbf\x62": "0001000561efbbbf62",
            b"\x65\xcc\x81": "0001000365cc81",
        }
        for reason, expected in accepted.items():
            self.assertEqual(c.diagnostic_payload(1, reason), h(expected))
        for reason in (h("efbbbf"), h("efbbbf61"), b"a" * 1022 + h("efbbbf")):
            with self.assertRaises(ValueError):
                c.diagnostic_payload(1, reason)
        self.assertEqual(len(c.diagnostic_payload(1, b"a" * 1021 + h("efbbbf"))), 4 + 1024)


class CryptographyVector(unittest.TestCase):
    def test_identity_encryption(self):
        seed = h("202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f")
        persistent_private = h("606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f")
        persistent_public = c.x25519_public(persistent_private)
        self.assertEqual(persistent_public, h("675dd574ed7789310b3d2e7681f3790b466c773b1521fecf36577958371ea52f"))
        recipient = c.cr2se_id(c.ed25519_public(seed))
        self.assertEqual(
            c.ed25519_sign(seed, c.encryption_binding_message(persistent_public)),
            h("180898213e453d8621f8168c6fb893bfd6603c3d4e7ef980825f69c0646187ef7855b8538f6314fbe6da2e7ba5bb90fd34dbf94793784ef9d434b2586a1f4a00"),
        )
        nonce = h("808182838485868788898a8b8c8d8e8f9091929394959697")
        plaintext = b"CR2SE identity encryption test"
        header, sealed, key = c.identity_encrypt(
            recipient, persistent_public,
            h("404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f"), nonce, plaintext,
        )
        self.assertEqual(key, h("15fdb51cf1366090a57b5235d5af7b3fb5e7b844f4e38d8f39719fbdbe99d92e"))
        self.assertEqual(len(header), 132)
        self.assertEqual(sealed, h("e63419659e5234ee137b4d1f4efdb8db29a209310386ccfca7137f7c55cb440ab2354765a9e06b466aef06931940"))
        self.assertEqual(c.identity_decrypt(persistent_private, header + sealed), plaintext)
        tampered = bytearray(header + sealed)
        tampered[-1] ^= 1
        with self.assertRaises(Exception):
            c.identity_decrypt(persistent_private, bytes(tampered))


class RecordVectors(unittest.TestCase):
    def test_peer_protocol_vectors(self):
        self.assertEqual(
            c.control_record(b'{"type":"board.get"}'),
            h("01 00000014 7b2274797065223a22626f6172642e676574227d"),
        )
        self.assertEqual(c.body_record(0, 0, b"abc"), h("02 0000000f 00000000 0000000000000000 616263"))


class DiscoveryFeedsFiles(unittest.TestCase):
    seed = h("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")

    def test_address_record(self):
        public = c.ed25519_public(self.seed)
        self.assertEqual(public, h("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"))
        identity = c.cr2se_id(public)
        self.assertEqual(identity, h("c15712089820d9be130963d9c25b411f8801a3d62ab7d5f547437e21e6fbbedb"))
        endpoint = c.endpoint_ipv4(bytes([192, 0, 2, 1]), 8042)
        self.assertEqual(endpoint, h("000004c00002011f6a"))
        signing = c.address_signing_bytes(identity, public, 1, 1700000000, 1700003600, [endpoint])
        self.assertEqual(signing, h("43523253452d444953434f564552592d414444524553532d5631c15712089820d9be130963d9c25b411f8801a3d62ab7d5f547437e21e6fbbedbd75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a0000000000000001000000006553f100000000006553ff100001000004c00002011f6a"))
        self.assertEqual(c.sha256(signing), h("f1859799121c80026148fbd2f6583d296fc5d6591ed24af3ff1759bc30873484"))
        self.assertEqual(
            c.ed25519_sign(self.seed, signing),
            h("5b46a3751f31c4e49b73cf9ea94ebee18670bc45831a61d8867073a3278b011e264e590156143cdff434a01107ea7b0deea2a1aed3c0182ca33dedce14fac506"),
        )

    def test_feed_message(self):
        public = c.ed25519_public(self.seed)
        canonical = c.message_bytes(bytes(range(32)), c.cr2se_id(public), 0, "hi")
        self.assertEqual(canonical, h("43523253452d4f50454e2d534f4349414c2d4d4553534147452d5631000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1fc15712089820d9be130963d9c25b411f8801a3d62ab7d5f547437e21e6fbbedb00000000000000000000000000000002686900000000"))
        self.assertEqual(c.sha256(canonical), h("53f92cbe295e2b5ee4d3748868a70088f7d69b090e89483811badd30c43eab8a"))
        self.assertEqual(
            c.ed25519_sign(self.seed, c.message_signing_bytes(canonical)),
            h("43e0c543653248e742ab29ff23c58a36e95af41487e459382551850a2f29733a911c9dc95c19a05b161c6b6b8f4527ef76ad6cfd135b7f34c6f9353dcba2e606"),
        )

    def test_smallest_manifest(self):
        empty = c.sha256(b"")
        encoded = c.manifest(16384, [(["a"], 0, [], empty)])
        self.assertEqual(len(encoded), 70)
        self.assertEqual(encoded, h("4352325345504653010000400000000001000000010000000161000000000000000000000000e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"))
        self.assertEqual(c.sha256(encoded), h("8faf21bb74074d60be59a2b014739ba4fc9bc194bdc40396cf4bdc3c35a1fbd1"))


class GoldenFixtures(unittest.TestCase):
    def test_typed_values_and_framing_are_reproduced_byte_for_byte(self):
        values = json.loads((FIXTURES / "values.json").read_text())
        for case in values["typedValues"]:
            body = json.dumps(case["metadataJson"], separators=(",", ":"), sort_keys=True, ensure_ascii=False).encode()
            self.assertEqual(c.control_record(body).hex(), case["controlRecordHex"], case["id"])
            self.assertEqual(body.hex(), case["controlBodyUtf8Hex"], case["id"])
        framing = values["framing"]
        self.assertEqual(c.control_record(b'{"type":"board.get"}').hex(), framing["controlBoardGet"]["recordHex"])
        body = framing["bodyAbc"]
        self.assertEqual(c.body_record(body["bodyId"], body["offset"], bytes.fromhex(body["dataHex"])).hex(), body["recordHex"])
        detached = framing["detachedBytes"]
        payload = bytes(i % 251 for i in range(5000))
        metadata = json.dumps(detached["metadataJson"], separators=(",", ":"), sort_keys=True).encode()
        stream = c.control_record(metadata) + c.body_record(0, 0, payload)
        self.assertEqual(stream.hex(), detached["streamHex"])
        expected = [("control", metadata), ("body", 0, 0, payload)]
        for cut in detached["splits"]:
            self.assertEqual(c.split_records(stream, [cut]), expected, cut)
        self.assertEqual(c.split_records(stream, range(1, len(stream), 7)), expected)

    def test_captured_exchanges_parse_and_balance(self):
        for name in ("exchange_third_party_store", "exchange_refused"):
            fixture = json.loads((FIXTURES / f"{name}.json").read_text())
            for record in fixture["records"]:
                raw = bytes.fromhex(record["hex"])
                parsed = c.split_records(raw)
                self.assertEqual(len(parsed), 1)
                if parsed[0][0] == "control":
                    self.assertEqual(json.loads(parsed[0][1]), record["decoded"])
                    self.assertEqual(c.control_record(parsed[0][1]), raw)
        store = json.loads((FIXTURES / "exchange_third_party_store.json").read_text())
        decoded = [r["decoded"] for r in store["records"] if r["node"] == "alice" and r["decoded"]]
        result = next(d for d in decoded if d.get("type") == "result")
        self.assertEqual(int(result["finalPrice"]), store["price"])
        transfer = next(d for d in decoded if d.get("type") == "ledger.transfer.result")
        self.assertEqual(int(transfer["amount"]), store["price"] + store["transferFee"])
        self.assertEqual(int(transfer["fee"]), store["transferFee"])
        # The signed order carries the transfer: its Base64 decodes to bytes.
        order = next(d for d in decoded if d.get("type") == "ledger.transfer" and d["maximumFee"] == "2")
        self.assertGreater(len(base64.b64decode(order["order"])), 64)
        refused = json.loads((FIXTURES / "exchange_refused.json").read_text())
        failures = [r["decoded"] for r in refused["records"] if r["decoded"] and r["decoded"].get("type") == "failure"]
        self.assertEqual({f["code"] for f in failures}, {"not_authorized"})
        self.assertEqual(refused["balanceChanges"]["bobIssuedToAlice"], 0)

    def test_node_api_blob_exchange(self):
        fixture = json.loads((FIXTURES / "node_api_blobs.json").read_text())
        steps = fixture["exchanges"]
        self.assertEqual(steps[1]["request"]["data"], base64.b64encode(b"hello").decode())
        self.assertEqual(steps[1]["response"]["result"]["written"], 5)
        self.assertEqual(base64.b64decode(steps[3]["response"]["result"]["data"]), b"ell")
        self.assertEqual(base64.b64decode(steps[4]["response"]["result"]["data"]), b"o")
        for step in steps:
            self.assertEqual(step["response"]["ok"], True)
        # uint64 values are decimal strings on this interface.
        self.assertEqual(steps[0]["request"]["length"], "5")


if __name__ == "__main__":
    unittest.main()
