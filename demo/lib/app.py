#!/usr/bin/env python3
"""A local application driving its own node through the standard Node API with the independent Python client.

The node is configured with a Node API on loopback (allowing the demo network's private addresses), one client token and a
spending allowance. Every few seconds this script opens a session through `node_api_client.py` and runs a small journey:
connect to carol, read her Board and a service definition, run a computation, store a blob at dave, check it and read the
credit balance.
"""
import base64
import hashlib
import json
import os
import subprocess
import sys
import time

import demolib as d

ROOT = "/data/app"
API = "127.0.0.1:7372"
CLIENT = os.path.join(os.path.dirname(__file__), "node_api_client.py")


def initialize():
    if os.path.exists(f"{ROOT}/public-id"):
        return
    config = {"version": 1, "nodeApi": {"listen": API, "allowPrivateAddresses": True,
                                         "clients": {"dash": {"spending": 10**11, "perRequest": 10**8}}}}
    os.makedirs("/data", exist_ok=True)
    open("/data/app.json", "w").write(json.dumps(config))
    status, _, err = d.run(["node-init", "--node-root", ROOT, "--config", "/data/app.json"])
    if status != 0:
        sys.exit(err)
    status, _, err = d.run(["node-api-token", "--node-root", ROOT, "--client", "dash", "--create", "/data/app.token"])
    if status != 0:
        sys.exit(err)


def journey(carol, dave, count):
    data = os.urandom(2000)
    open("/tmp/app-blob", "wb").write(data)
    lines = [
        {"id": "open", "operation": "connection.open", "address": d.PROVIDERS["carol"], "port": d.PORT,
         "expected_peer_id": carol},
        "@save C result.connection_id",
        {"id": "board", "operation": "board.get", "connection_id": "{{C}}"},
        {"id": "def", "operation": "service.get", "connection_id": "{{C}}", "offering_id": "computation-standard"},
        {"id": "run", "operation": "service.invoke", "connection_id": "{{C}}", "offering_id": "computation-standard",
         "service": "cr2se.computation", "service_version": 1, "credit_issuer": carol, "maximum_price": "5",
         "arguments": {"language": "javascript", "languageVersion": "ECMAScript 2024",
                       "source": f"({count} * 2).toString()", "maxExecutionMilliseconds": "1000"}},
        {"id": "open2", "operation": "connection.open", "address": d.PROVIDERS["dave"], "port": d.PORT,
         "expected_peer_id": dave},
        "@save D result.connection_id",
        "@put /tmp/app-blob",
        "@save BLOB blob_id",
        {"id": "store", "operation": "service.invoke", "connection_id": "{{D}}", "offering_id": "storage-standard",
         "service": "cr2se.storage", "service_version": 1, "credit_issuer": dave, "maximum_price": "100000",
         "arguments": {"operation": "store", "sizeBytes": "2000", "retentionSeconds": "60",
                       "contentHash": {"$base64": base64.b64encode(hashlib.sha256(data).digest()).decode()},
                       "data": {"$blob": "{{BLOB}}", "length": "2000"}}},
        {"id": "balance", "operation": "ledger.balance", "connection_id": "{{D}}"},
    ]
    script = "\n".join(line if isinstance(line, str) else json.dumps(line) for line in lines) + "\n"
    started = time.time()
    done = subprocess.run([sys.executable, CLIENT, API, "/data/app.token"], input=script, capture_output=True, text=True,
                          timeout=180)
    replies = {}
    for line in done.stdout.splitlines():
        try:
            value = json.loads(line)
            replies[value.get("id")] = value
        except ValueError:
            pass
    for name in ("board", "def", "run", "store", "balance"):
        reply = replies.get(name)
        outcome = "ok" if reply and reply.get("ok") else (reply or {}).get("error", {}).get("code", "no_reply")
        d.record("app", f"node-api-{name}", outcome, seconds=time.time() - started)


def main():
    initialize()
    for role in d.PROVIDERS:
        d.read_wait(f"{d.SHARED}/ready/{role}")
    process = d.start_node(ROOT, None, [d.contact("carol"), d.contact("dave")], "/data/app.log")
    node_id = open(f"{ROOT}/public-id").read().strip()
    d.register_as_client("app", ROOT, node_id, ["carol", "dave"])
    d.log("app", f"driving {node_id} through the Node API at {API}")
    carol, dave = d.provider_id("carol"), d.provider_id("dave")
    count = 0
    while True:
        count += 1
        try:
            journey(carol, dave, count)
        except subprocess.TimeoutExpired:
            d.record("app", "node-api-journey", "timeout")
        time.sleep(5)


if __name__ == "__main__":
    main()
