#!/usr/bin/env python3
"""A Node API client written from the CR2SE Node API specification (modules/node-api/README.md), not from TalkSphere.

Usage: node_api_client.py ADDRESS TOKEN_FILE < requests

It speaks the same small command language as TalkSphere's Rust example client, so one script drives both:

- a JSON request object is sent (an `id` is added when absent) and every line received up to its terminal response is
  printed, progress events included;
- `@put PATH` uploads a file as a finished blob in 65536-byte chunks and prints {"blob_id","length"};
- `@get BLOB_ID PATH` reads a finished blob into a new file and prints {"blob_id","length"};
- `@save NAME PATH` remembers the value at a dot-separated PATH of the last response as NAME, and `{{NAME}}` in a later
  line is replaced by it.

Framing is one UTF-8 JSON object per line, LF terminated, at most 1,048,576 bytes; bytes are padded Base64 and uint64
values are decimal strings. Exit status: 0 success, 1 failure (session not opened or ended), 2 invalid input.
"""
import base64
import json
import socket
import sys

CHUNK = 65536


class Session:
    def __init__(self, sock):
        self.sock = sock
        self.reader = sock.makefile("rb")
        self.counter = 0
        self.last = None

    def call(self, request, echo=True):
        if "id" not in request:
            self.counter += 1
            request["id"] = f"c{self.counter}"
        self.sock.sendall(json.dumps(request, separators=(",", ":")).encode() + b"\n")
        while True:
            line = self.reader.readline()
            if not line:
                return None
            if echo:
                sys.stdout.write(line.decode())
                sys.stdout.flush()
            value = json.loads(line)
            # Progress events carry no terminal result; the response with our id and an `ok` member ends the request.
            if "event" not in value and value.get("id") == request["id"]:
                self.last = value
                return value

    def put(self, path):
        data = open(path, "rb").read()
        created = self.call({"operation": "blob.create", "length": str(len(data))}, echo=False)
        if not created or not created.get("ok"):
            return None
        blob = created["result"]["blob_id"]
        for offset in range(0, len(data), CHUNK):
            chunk = data[offset : offset + CHUNK]
            written = self.call(
                {"operation": "blob.write", "blob_id": blob, "offset": str(offset),
                 "data": base64.b64encode(chunk).decode()},
                echo=False,
            )
            if not written or not written.get("ok"):
                return None
        finished = self.call({"operation": "blob.finish", "blob_id": blob}, echo=False)
        if not finished or not finished.get("ok"):
            return None
        return {"blob_id": blob, "length": finished["result"]["length"]}

    def get(self, blob, path):
        out, offset = bytearray(), 0
        while True:
            read = self.call(
                {"operation": "blob.read", "blob_id": blob, "offset": str(offset), "length": CHUNK}, echo=False
            )
            if not read or not read.get("ok"):
                return None
            chunk = base64.b64decode(read["result"]["data"])
            out += chunk
            offset += len(chunk)
            if read["result"].get("eof") or not chunk:
                break
        with open(path, "xb") as handle:
            handle.write(out)
        return {"blob_id": blob, "length": str(len(out))}


def lookup(value, path):
    for part in path.split("."):
        value = value[part]
    return value


def main(argv):
    if len(argv) != 3:
        sys.stderr.write("usage: node_api_client.py ADDRESS TOKEN_FILE < requests\n")
        return 2
    address, token_file = argv[1], argv[2]
    try:
        token = open(token_file).read().strip()
    except OSError:
        sys.stderr.write("error: the token file is unreadable\n")
        return 1
    host, _, port = address.rpartition(":")
    try:
        sock = socket.create_connection((host, int(port)))
    except OSError:
        sys.stderr.write(f"error: the node is not reachable at {address}\n")
        return 1
    session = Session(sock)
    opened = session.call({"operation": "session.open", "version": 1, "token": token})
    if not opened or not opened.get("ok"):
        sys.stderr.write("error: the session was not opened\n")
        return 1
    saved = {}
    for line in sys.stdin:
        line = line.rstrip("\n")
        for name, value in saved.items():
            line = line.replace("{{" + name + "}}", value)
        if not line.strip():
            continue
        words = line.split()
        if words[0] == "@save" and len(words) == 3:
            saved[words[1]] = lookup(session.last, words[2])
            continue
        if words[0] == "@put" and len(words) == 2:
            result = session.put(words[1])
        elif words[0] == "@get" and len(words) == 3:
            result = session.get(words[1], words[2])
        else:
            try:
                request = json.loads(line)
            except ValueError:
                sys.stderr.write("error: an input line is neither JSON nor an @ command\n")
                return 2
            if session.call(request) is None:
                sys.stderr.write("error: the session ended\n")
                return 1
            continue
        if result is None:
            sys.stderr.write("error: the session ended\n")
            return 1
        session.last = result
        print(json.dumps(result, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
