#!/usr/bin/env python3
"""A demo client: a node that only connects outward and keeps using every provider and feature at random.

Environment: DEMO_SECONDS (0 = run until stopped), THINK (mean seconds between operations).

Each operation is recorded under /shared/results for the monitor. Some operations are deliberately hostile or unlucky:
a store with too small a budget, an unknown lease, a computation that never ends, a crash of the node's own process and a
loss of its whole device followed by a restore from backup.
"""
import json
import os
import random
import shutil
import socket
import subprocess
import sys
import time

import demolib as d

NAME = socket.gethostname()
ROOT = f"/data/{NAME}"
DURATION = int(os.environ.get("DEMO_SECONDS", "0"))
THINK = float(os.environ.get("THINK", "2"))
SPEND = 2_000_000  # above the dearest store here (2000 bytes for 300 s), so only the deliberate underfunded one is refused
rng = random.Random()
state = {"process": None}


def contacts():
    return [d.contact(role) for role in d.PROVIDERS]


def start():
    state["process"] = d.start_node(ROOT, None, contacts(), f"/data/{NAME}.log")


def me():
    return open(f"{ROOT}/public-id").read().strip()


def setup():
    """Create the node, start it, get funded by every provider and publish the credential others encrypt messages to."""
    os.makedirs("/data", exist_ok=True)
    if not os.path.exists(f"{ROOT}/public-id"):
        status, out, err = d.run(["node-init", "--node-root", ROOT])
        if status != 0:
            sys.exit(f"node-init failed: {err}")
    for role in d.PROVIDERS:
        d.read_wait(f"{d.SHARED}/ready/{role}")
    start()
    d.register_as_client(NAME, ROOT, me(), ["alice", "carol", "dave"])
    # erin's shop is paid in carol's credits: carol funds this client, and erin only needs to be trusted, which her loop does.
    d.write_atomic(f"{d.SHARED}/credentials/{me()}.json", json.dumps(d.ctl(ROOT, "credential")))
    for role in ("alice", "carol", "dave", "erin"):
        retry(lambda: d.ctl(ROOT, "fetch", "--contact", d.contact(role)))
    d.read_wait(f"{d.SHARED}/granted/erin/{me()}")
    d.log(NAME, f"ready as {me()}")


def retry(action, attempts=20):
    for attempt in range(attempts):
        try:
            return action()
        except d.CtlError:
            time.sleep(1)
    return None


def leases(provider=None):
    try:
        found = d.ctl(ROOT, "leases")
    except d.CtlError:
        return []
    live = [lease for lease in found if lease.get("state") == "active" and lease.get("expiresAt", 0) > time.time() + 3]
    if provider:
        live = [lease for lease in live if lease["provider"] == d.provider_id(provider)]
    return live


def payload(size=None):
    path = f"/tmp/{NAME}-object"
    # The first byte is 0x00 so a paid byte check at offset 0 has a known right answer (an encrypted object starts 0x01).
    open(path, "wb").write(b"\x00" + os.urandom((size or rng.randint(8, 2000)) - 1))
    return path


# ----- operations: each returns a node-ctl reply (or raises CtlError) and is recorded by `timed`.

def store(encrypt=False):
    role = d.pick(rng, ["alice", "dave"])
    args = ["store", "--contact", d.contact(role), "--file", payload(), "--retention-seconds",
            rng.choice([60, 120, 300]), "--max-spend", SPEND]
    return d.ctl(ROOT, *args, *(["--encrypt"] if encrypt else []))


def store_underfunded():
    """A budget far below the price: refused before anything is sent and nothing is charged."""
    return d.ctl(ROOT, "store", "--contact", d.contact("dave"), "--file", payload(), "--retention-seconds", 60,
                 "--max-spend", 1)


def store_third_party():
    """The shop's Storage is paid in carol's credits: the node learns carol's transfer fee, binds one transfer and settles."""
    return d.ctl(ROOT, "store", "--contact", d.contact("erin"), "--file", payload(), "--retention-seconds", 60,
                 "--max-spend", SPEND, "--issuer", d.contact("carol"))


def with_lease(operation):
    found = leases()
    if not found:
        return None
    return operation(d.pick(rng, found))


def retrieve():
    return with_lease(lambda lease: d.ctl(ROOT, "retrieve", "--lease", lease["leaseId"], "--provider",
                                          lease["provider"], "--max-spend", SPEND))


def check():
    def run(lease):
        return d.ctl(ROOT, "check", "--lease", lease["leaseId"], "--provider", lease["provider"], "--max-spend",
                     SPEND, "--offset", 0, "--expected-byte", "01" if lease.get("encryption") else "00")
    return with_lease(run)


def renew():
    return with_lease(lambda lease: d.ctl(ROOT, "renew", "--lease", lease["leaseId"], "--provider",
                                          lease["provider"], "--seconds", 60, "--max-spend", SPEND))


def remove():
    return with_lease(lambda lease: d.ctl(ROOT, "remove", "--lease", lease["leaseId"], "--provider",
                                          lease["provider"], "--max-spend", SPEND))


def unknown_lease():
    """A lease that never existed is refused the same way as a foreign one."""
    return d.ctl(ROOT, "retrieve", "--lease", os.urandom(32).hex(), "--provider", d.provider_id("dave"),
                 "--max-spend", SPEND)


def fulfil():
    """Keep one of alice's wanted objects and earn her credits."""
    return d.ctl(ROOT, "fulfil", "--contact", d.contact("alice"))


def message():
    peers = [f[:-5] for f in os.listdir(f"{d.SHARED}/credentials") if f[:-5] != me()]
    if not peers:
        return None
    peer = d.pick(rng, peers)
    credential = f"/tmp/{NAME}-credential"
    open(credential, "w").write(open(f"{d.SHARED}/credentials/{peer}.json").read())
    reply = d.ctl(ROOT, "message-send", "--to", peer, "--credential", credential, "--file", payload(rng.randint(8, 500)),
                  "--via", d.contact("carol"), "--retention-seconds", 300, "--max-spend", SPEND)
    failure = reply["servers"][0].get("error")
    if failure:
        raise d.CtlError(failure, reply["servers"][0].get("message", ""))
    return {"price": reply["servers"][0].get("price", 0)}


def inbox():
    found = d.ctl(ROOT, "message-inbox", "--via", d.contact("carol"), "--max-spend", SPEND)
    read = 0
    for item in found.get("messages", [])[:3]:
        if item.get("read"):
            continue
        target = f"/tmp/{NAME}-message-{item['messageId'][:8]}"
        try:
            d.ctl(ROOT, "message-read", "--message", item["messageId"], "--output", target, "--max-spend", SPEND)
            read += 1
        except d.CtlError:
            pass
        finally:
            if os.path.exists(target):
                os.remove(target)
    return {"price": 0, "read": read}


def page():
    site = f"/tmp/{NAME}-site"
    shutil.rmtree(site, ignore_errors=True)
    os.makedirs(f"{site}/img")
    open(f"{site}/index.html", "w").write(f"<h1>{NAME}</h1><p>{time.time()}</p>")
    open(f"{site}/img/logo.svg", "w").write("<svg/>")
    reply = d.ctl(ROOT, "page-publish", "--dir", site, "--via", d.contact("carol"), "--retention-seconds", 300,
                  "--max-spend", SPEND)
    d.write_atomic(f"{d.SHARED}/publishers/{me()}", "ok")
    return reply


def page_get():
    publishers = os.listdir(f"{d.SHARED}/publishers") if os.path.isdir(f"{d.SHARED}/publishers") else []
    if not publishers:
        return None
    target = f"/tmp/{NAME}-page-{int(time.time() * 1000)}"
    try:
        return d.ctl(ROOT, "page-get", "--publisher", d.pick(rng, publishers), "--via", d.contact("carol"),
                     "--output", target, "--max-spend", SPEND)
    finally:
        shutil.rmtree(target, ignore_errors=True)


def feed():
    d.ctl(ROOT, "feed-post", "--body", f"{NAME} says {rng.randint(0, 10**6)}", "--via", d.contact("carol"),
          "--retention-seconds", 300, "--max-spend", SPEND)
    publishers = [f[:-5] for f in os.listdir(f"{d.SHARED}/credentials")]
    d.ctl(ROOT, "feed-follow", "--publisher", d.pick(rng, publishers), "--hosts", d.contact("carol"))
    d.ctl(ROOT, "feed-follow", "--publisher", d.provider_id("carol"), "--direct", d.contact("carol"))
    return d.ctl(ROOT, "feed-read", "--max-spend", SPEND)


def discovery():
    return d.ctl(ROOT, "discovery-resolve", "--identity", d.provider_id("alice"), "--via", d.provider_id("carol"),
                 "--max-spend", SPEND)


def download():
    """Locate alice's share through carol's index and download it from alice, verifying every piece."""
    share = open(f"{d.SHARED}/share").read().strip()
    target = f"/tmp/{NAME}-download-{int(time.time() * 1000)}"
    try:
        return d.ctl(ROOT, "files-download", "--share", share, "--locate", "--indexers", d.provider_id("carol"),
                     "--max-spend", SPEND, "--output", target)
    finally:
        shutil.rmtree(target, ignore_errors=True)


def compute(kind):
    sources = {
        "value": "[3, 1, 2].sort().join(' < ')",
        "error": "throw new Error('demo failure')",
        "limit": "for (;;) {}",
    }
    return d.ctl(ROOT, "compute", "--via", d.contact("carol"), "--source", sources[kind], "--max-ms", 500,
                 "--max-spend", 100)


# ----- lifecycle: the whole device is lost, or the process dies.

def device_loss():
    """Back up, lose the root, restore on a fresh one and keep going: the replacement-device story, repeated."""
    process = state["process"]
    process.terminate()
    process.wait(timeout=30)
    backup = f"/data/{NAME}-backup"
    shutil.rmtree(backup, ignore_errors=True)
    status, _, err = d.run(["node-backup", "--node-root", ROOT, "--output", backup])
    if status != 0:
        raise d.CtlError("backup_failed", err.strip())
    shutil.rmtree(ROOT)
    status, _, err = d.run(["node-restore", "--backup", backup, "--node-root", ROOT])
    if status != 0:
        raise d.CtlError("restore_failed", err.strip())
    open(f"{ROOT}/registered", "w").write("ok")
    start()
    for role in d.PROVIDERS:
        retry(lambda: d.ctl(ROOT, "fetch", "--contact", d.contact(role)))
    return {"restored": me()}


def crash():
    """Kill the process without a drain, as a power cut would, and let recovery run on the next start."""
    process = state["process"]
    process.kill()
    process.wait()
    start()
    for role in d.PROVIDERS:
        retry(lambda: d.ctl(ROOT, "fetch", "--contact", d.contact(role)))
    return {"recovered": me()}


OPERATIONS = [
    (10, "store", lambda: store(False)),
    (6, "store-encrypted", lambda: store(True)),
    (3, "store-third-party", store_third_party),
    (2, "store-underfunded", store_underfunded),
    (6, "retrieve", retrieve),
    (4, "check", check),
    (3, "renew", renew),
    (2, "remove", remove),
    (1, "retrieve-unknown", unknown_lease),
    (4, "wanted-fulfil", fulfil),
    (6, "message-send", message),
    (5, "message-inbox", inbox),
    (3, "page-publish", page),
    (3, "page-get", page_get),
    (4, "feed", feed),
    (3, "discovery-resolve", discovery),
    (3, "files-download", download),
    (4, "compute-value", lambda: compute("value")),
    (2, "compute-error", lambda: compute("error")),
    (1, "compute-time-limit", lambda: compute("limit")),
    (1, "device-loss", device_loss),
    (1, "crash-recovery", crash),
]


def main():
    setup()
    end = time.time() + DURATION if DURATION else None
    weights = [weight for weight, _, _ in OPERATIONS]
    while end is None or time.time() < end:
        _, name, action = rng.choices(OPERATIONS, weights)[0]
        # A lifecycle event makes no sense twice in a row soon; the weights already keep them rare.
        d.timed(NAME, name, action)
        time.sleep(rng.expovariate(1 / THINK) if THINK else 0)
    d.log(NAME, "finished")
    state["process"].terminate()


if __name__ == "__main__":
    main()
