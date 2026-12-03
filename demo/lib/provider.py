#!/usr/bin/env python3
"""A demo provider: initializes its node, serves it, funds registered clients and runs its role's background work.

Usage: provider.py ROLE   (alice | carol | dave | erin)

- alice: Public Files host and the wanted-Storage publisher (clients earn her credits by keeping her objects).
- carol: the hub: Discovery, Messaging, hosted publications, a direct feed, Computation and the issuer of credits that
  pay the shop; she charges a transfer fee of 2.
- dave: a plain Storage provider.
- erin: a shop whose Storage is paid in carol's credits (third-party settlement).
"""
import json
import os
import sys
import time
import zlib

import demolib as d

ROLE = sys.argv[1]
ROOT = f"/data/{ROLE}"
CAPACITY = {"bytes": 256 * 1024 * 1024, "leases": 4096, "operations": 4096, "perOwner": 512}
STORAGE = {"credits": {"issuance": d.ISSUANCE}, "capacity": CAPACITY}


def config():
    """The node.json of this role; erin's names carol's ID, which carol publishes under /shared/ids."""
    if ROLE == "alice":
        return {"version": 1, **STORAGE, "files": {}}
    if ROLE == "carol":
        return {
            "version": 1, "credits": {"issuance": d.ISSUANCE, "fee": 2}, "capacity": CAPACITY,
            "messaging": {}, "hostedPublications": {}, "feeds": {}, "discovery": {},
            "computation": {"info": {"maximumExecutionMilliseconds": 2000, "maximumResultBytes": 256}},
        }
    if ROLE == "dave":
        return {"version": 1, **STORAGE}
    # erin's offering is the default Storage terms, edited after node-init to name carol as the credit issuer.
    return {"version": 1, "credits": {"issuance": d.ISSUANCE, "thirdParty": True}, "capacity": CAPACITY}


def policy():
    """Peer policy: alice wants objects kept for 5 minutes, and everyone allows many pending operations."""
    document = {"version": 1, "quota": {"pending": 64}, "admission": {"connections": 256, "perPeerConnections": 8}}
    if ROLE == "alice":
        document["credit"] = {"wanted": {"creditsPerObject": 200, "maximumObjectBytes": 1024, "retentionSeconds": 300}}
    return document


def initialize():
    """Create the root once; later starts of the container reuse it."""
    if os.path.exists(f"{ROOT}/public-id"):
        return open(f"{ROOT}/public-id").read().strip()
    os.makedirs("/data", exist_ok=True)
    path = f"/data/{ROLE}.json"
    open(path, "w").write(json.dumps(config()))
    status, out, err = d.run(["node-init", "--node-root", ROOT, "--config", path])
    if status != 0:
        sys.exit(f"node-init failed: {err}")
    open(f"{ROOT}/policy.json", "w").write(json.dumps(policy()))
    if ROLE == "erin":
        # Name carol as the issuer of the credits that pay this shop; node-init wrote the full default offering.
        document = json.load(open(f"{ROOT}/node.json"))
        document["offering"]["creditIssuer"] = d.provider_id("carol")
        open(f"{ROOT}/node.json", "w").write(json.dumps(document))
    return out.strip()


def serve_args():
    """Contacts this node keeps connected: erin keeps a connection to carol so she can confirm payments."""
    if ROLE == "erin":
        return [d.contact("carol")]
    return []


def fund_clients():
    """Forever: answer every new /shared/clients/*.json with a grant and trust, then a marker the client waits for.

    A provider that is itself registered as a client (alice at carol) is skipped by its own loop, and one client's refusal
    never holds up the others.
    """
    me = open(f"{ROOT}/public-id").read().strip()
    seen = set()
    while True:
        try:
            names = sorted(os.listdir(f"{d.SHARED}/clients"))
        except FileNotFoundError:
            names = []
        for name in names:
            if not name.endswith(".json") or name in seen:
                continue
            try:
                client = json.load(open(f"{d.SHARED}/clients/{name}"))["id"]
                if client != me:
                    d.ctl(ROOT, "grant", "--peer", client, "--amount", d.GRANT, "--request-id",
                          zlib.crc32(client.encode()))
                    d.ctl(ROOT, "trust", "--peer", client, "--millionths", 1000)
                    d.write_atomic(f"{d.SHARED}/granted/{ROLE}/{client}", "ok")
                seen.add(name)
            except (ValueError, KeyError, d.CtlError) as error:
                d.log(ROLE, f"could not fund {name}: {error}")
        time.sleep(1)


def publish_status():
    """Write the node's own status for the monitor."""
    try:
        status = d.ctl(ROOT, "status")
        status["role"] = ROLE
        status["time"] = time.time()
        d.write_atomic(f"{d.SHARED}/status/{ROLE}.json", json.dumps(status))
    except d.CtlError:
        pass


def background():
    """Role work that makes the demo lively: wanted objects, a shared tree, address and share records, feed posts."""
    counter = 0
    if ROLE == "alice":
        tree = "/data/share"
        os.makedirs(f"{tree}/docs", exist_ok=True)
        open(f"{tree}/readme.txt", "w").write("A tree shared by alice through Public File Sharing.\n")
        open(f"{tree}/docs/large.bin", "wb").write(os.urandom(70_000))
        shared = d.ctl(ROOT, "files-share", "--path", tree)
        d.write_atomic(f"{d.SHARED}/share", shared["share"])
        d.read_wait(f"{d.SHARED}/granted/carol/{open(ROOT + '/public-id').read().strip()}")
        d.ctl(ROOT, "own", "--peer", d.provider_id("carol"), "--amount", d.GRANT)
        d.ctl(ROOT, "trust", "--peer", d.provider_id("carol"), "--millionths", 1000)
        carol = d.contact("carol")
        d.ctl(ROOT, "discovery-publish", "--via", carol, "--max-spend", 100000,
              "--endpoints", f"{d.PROVIDERS['alice']}:{d.PORT}")
        d.ctl(ROOT, "files-publish", "--share", shared["share"], "--via", carol, "--max-spend", 100000)
        d.log(ROLE, "address and share records indexed at carol")
    if ROLE == "erin":
        d.ctl(ROOT, "trust", "--peer", d.provider_id("carol"), "--millionths", 1000)
    while True:
        counter += 1
        publish_status()
        if ROLE == "alice" and counter % 10 == 1:
            wanted = f"/tmp/wanted-{counter}"
            open(wanted, "wb").write(os.urandom(256))
            try:
                d.ctl(ROOT, "wanted-add", "--file", wanted)
            except d.CtlError:
                pass
        if ROLE == "carol" and counter % 20 == 1:
            try:
                d.ctl(ROOT, "feed-post", "--body", f"carol's news #{counter}", "--own-feed")
            except d.CtlError:
                pass
        time.sleep(3)


def main():
    node_id = initialize()
    d.write_atomic(f"{d.SHARED}/ids/{ROLE}", node_id)
    d.log(ROLE, f"{node_id} at {d.PROVIDERS[ROLE]}:{d.PORT}")
    process = d.start_node(ROOT, f"{d.PROVIDERS[ROLE]}:{d.PORT}", serve_args())
    d.write_atomic(f"{d.SHARED}/ready/{ROLE}", "ok")
    import threading

    threading.Thread(target=fund_clients, daemon=True).start()
    try:
        if ROLE == "alice":
            # Alice is also a client of carol (Discovery); carol funds her like any other client.
            d.write_atomic(f"{d.SHARED}/clients/alice.json",
                           json.dumps({"id": node_id, "name": "alice"}))
        background()
    except KeyboardInterrupt:
        pass
    finally:
        process.terminate()
        process.wait(timeout=20)


if __name__ == "__main__":
    main()
