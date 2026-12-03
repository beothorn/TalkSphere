"""Shared helpers of the TalkSphere demo: running node-ctl, contacts, the shared volume and result records.

Every demo container mounts the volume `/shared`. Providers publish their public ID under `/shared/ids/`, clients ask to be
funded under `/shared/clients/`, providers answer with a marker under `/shared/granted/<provider>/`, and every operation a
client runs appends one JSON line under `/shared/results/`. Nothing here is protocol code: it only drives the `talksphere`
binary, exactly as an operator would.
"""
import json
import os
import random
import subprocess
import sys
import time

BINARY = os.environ.get("TALKSPHERE", "/usr/local/bin/talksphere")
SHARED = "/shared"
PORT = 7000
# Fixed addresses on the demo network: contacts need an IP, and the compose file pins each provider to one.
PROVIDERS = {
    "alice": "10.10.0.11",
    "carol": "10.10.0.12",
    "dave": "10.10.0.13",
    "erin": "10.10.0.14",
}
# Credits every provider issues to each client, and the amount a client records as owned.
GRANT = int(os.environ.get("GRANT", "10000000000"))
# A provider may issue this many credits in total; enough for many clients at GRANT each.
ISSUANCE = 10**13


class CtlError(Exception):
    """A node-ctl refusal: `code` is the node's error code (for example unknown_outcome) and `message` its text."""

    def __init__(self, code, message):
        super().__init__(f"{code}: {message}")
        self.code, self.message = code, message


def log(who, text):
    print(f"[{time.strftime('%H:%M:%S')}] {who}: {text}", flush=True)


def run(args, timeout=120, stdin=None):
    """Run the binary; return (status, stdout, stderr)."""
    done = subprocess.run(
        [BINARY, *args], capture_output=True, text=True, timeout=timeout, input=stdin
    )
    return done.returncode, done.stdout, done.stderr


def ctl(root, *args, timeout=120):
    """One node-ctl action; the parsed JSON reply, or CtlError."""
    status, out, err = run(["node-ctl", "--node-root", root, *map(str, args)], timeout=timeout)
    if status == 0:
        return json.loads(out) if out.strip() else {}
    text = err.strip().removeprefix("error: ")
    code, _, message = text.partition(": ")
    raise CtlError(code if " " not in code else "failed", message or text)


def contact(role):
    return f"{provider_id(role)}?address={PROVIDERS[role]}&port={PORT}"


def provider_id(role):
    return read_wait(f"{SHARED}/ids/{role}").strip()


def read_wait(path, timeout=600):
    """Block until `path` exists (another container creates it), then return its text."""
    deadline = time.time() + timeout
    while not os.path.exists(path):
        if time.time() > deadline:
            sys.exit(f"timed out waiting for {path}")
        time.sleep(0.5)
    time.sleep(0.05)
    return open(path).read()


def write_atomic(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    temporary = f"{path}.{os.getpid()}.tmp"
    with open(temporary, "w") as handle:
        handle.write(text)
    os.replace(temporary, path)


def wait_socket(root, timeout=120):
    deadline = time.time() + timeout
    while not os.path.exists(f"{root}/control.sock"):
        if time.time() > deadline:
            sys.exit("the node never opened its control socket")
        time.sleep(0.2)


def start_node(root, listen=None, contacts=(), log_path=None):
    """Start `serve --node-root` and return the process once its control socket exists."""
    args = [BINARY, "serve", "--node-root", root]
    if listen:
        args += ["--listen", listen]
    for peer in contacts:
        args += ["--contact", peer]
    output = open(log_path or f"{root}.log", "ab")
    process = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=output)
    wait_socket(root)
    return process


def register_as_client(name, root, node_id, funders, owned_by=None):
    """Ask each provider in `funders` for credits, then record them and trust the provider.

    The providers' registration loops (provider.py) answer with a marker; `own` and `trust` are absolute and are done once
    per root, so a restarted container does not reset its balances to the grant.
    """
    done = f"{root}/registered"
    if os.path.exists(done):
        return
    write_atomic(f"{SHARED}/clients/{node_id}.json", json.dumps({"id": node_id, "name": name}))
    for role in funders:
        read_wait(f"{SHARED}/granted/{role}/{node_id}")
        peer = provider_id(role)
        ctl(root, "own", "--peer", peer, "--amount", GRANT)
        ctl(root, "trust", "--peer", peer, "--millionths", 1000)
    open(done, "w").write("ok")


def record(client, operation, outcome, detail="", price=0, seconds=0.0):
    """Append one operation result for the monitor."""
    line = json.dumps(
        {"t": time.time(), "client": client, "op": operation, "outcome": outcome,
         "detail": detail[:160], "price": price, "seconds": round(seconds, 3)}
    )
    path = f"{SHARED}/results/{client}.jsonl"
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "a") as handle:
        handle.write(line + "\n")


def timed(client, operation, action):
    """Run `action()`, record its outcome (ok, unknown_outcome, or the node's error code) and return its result or None."""
    started = time.time()
    try:
        result = action()
        if result is None:
            record(client, operation, "skipped", "nothing to act on yet", seconds=time.time() - started)
            return None
        price = result.get("price", 0) if isinstance(result, dict) else 0
        record(client, operation, "ok", price=price if isinstance(price, int) else 0,
               seconds=time.time() - started)
        return result
    except CtlError as error:
        record(client, operation, error.code, error.message, seconds=time.time() - started)
    except subprocess.TimeoutExpired:
        record(client, operation, "timeout", seconds=time.time() - started)
    return None


def pick(rng, options):
    return options[rng.randrange(len(options))]


def seeded(name):
    return random.Random(f"{name}{time.time()}")
