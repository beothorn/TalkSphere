#!/usr/bin/env python3
"""The demo's dashboard: aggregates every client's results and every provider's status, prints a table and serves it.

Open http://localhost:8080 for the page (it refreshes itself) or /summary.json for the data.
"""
import glob
import html
import json
import os
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import demolib as d


def load():
    """Every recorded result so far."""
    rows = []
    for path in glob.glob(f"{d.SHARED}/results/*.jsonl"):
        with open(path) as handle:
            for line in handle:
                try:
                    rows.append(json.loads(line))
                except ValueError:
                    pass
    return rows


def providers():
    out = {}
    for path in glob.glob(f"{d.SHARED}/status/*.json"):
        try:
            status = json.load(open(path))
            out[status["role"]] = {
                "connections": status.get("connections"),
                "leases": status.get("leases"),
                "unknownOutcomes": status.get("unknownOutcomes"),
                "age": round(time.time() - status.get("time", 0)),
            }
        except (ValueError, KeyError, OSError):
            pass
    return out


def summary():
    rows = load()
    by_op = {}
    for row in rows:
        entry = by_op.setdefault(row["op"], {"ok": 0, "other": {}, "credits": 0, "seconds": 0.0, "n": 0})
        entry["n"] += 1
        entry["seconds"] += row.get("seconds", 0)
        if row["outcome"] == "ok":
            entry["ok"] += 1
            entry["credits"] += row.get("price", 0)
        else:
            entry["other"][row["outcome"]] = entry["other"].get(row["outcome"], 0) + 1
    clients = sorted({row["client"] for row in rows})
    started = min((row["t"] for row in rows), default=time.time())
    return {
        "operations": len(rows),
        "clients": len(clients),
        "elapsedSeconds": round(time.time() - started),
        "creditsSpent": sum(e["credits"] for e in by_op.values()),
        "byOperation": {k: {**v, "seconds": round(v["seconds"], 1)} for k, v in sorted(by_op.items())},
        "providers": providers(),
    }


def table(data):
    lines = [f"{data['operations']} operations by {data['clients']} clients in {data['elapsedSeconds']} s; "
             f"{data['creditsSpent']} credits spent"]
    lines.append(f"{'operation':<22}{'ok':>6}{'other outcomes'}")
    for name, entry in data["byOperation"].items():
        other = ", ".join(f"{k} {v}" for k, v in sorted(entry["other"].items()))
        lines.append(f"{name:<22}{entry['ok']:>6}  {other}")
    for role, status in sorted(data["providers"].items()):
        lines.append(f"provider {role}: {status}")
    return "\n".join(lines)


def page(data):
    rows = "".join(
        f"<tr><td>{html.escape(name)}</td><td>{e['ok']}</td><td>{html.escape(', '.join(f'{k} {v}' for k, v in sorted(e['other'].items())))}</td>"
        f"<td>{e['credits']}</td></tr>"
        for name, e in data["byOperation"].items()
    )
    cards = "".join(
        f"<div class=c><b>{html.escape(role)}</b><br>{s['connections']} connections<br>{s['leases']} leases<br>"
        f"{s['unknownOutcomes']} unknown outcomes</div>"
        for role, s in sorted(data["providers"].items())
    )
    return f"""<!doctype html><meta charset=utf-8><meta http-equiv=refresh content=3><title>TalkSphere demo</title>
<style>body{{font:15px system-ui;margin:2rem;max-width:60rem}}table{{border-collapse:collapse;width:100%}}
td,th{{border-bottom:1px solid #8884;padding:.25rem .5rem;text-align:left}}.c{{display:inline-block;margin:0 1rem 1rem 0;
padding:.5rem 1rem;border:1px solid #8886;border-radius:.5rem}}</style>
<h1>TalkSphere demo</h1><p>{data['operations']} operations by {data['clients']} clients in {data['elapsedSeconds']} s;
{data['creditsSpent']} credits spent.</p>{cards}
<table><tr><th>operation</th><th>ok</th><th>other outcomes</th><th>credits</th></tr>{rows}</table>"""


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        data = summary()
        if self.path.startswith("/summary.json"):
            body, kind = json.dumps(data, indent=1).encode(), "application/json"
        else:
            body, kind = page(data).encode(), "text/html; charset=utf-8"
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def main():
    os.makedirs(f"{d.SHARED}/results", exist_ok=True)
    threading.Thread(target=ThreadingHTTPServer(("0.0.0.0", 8080), Handler).serve_forever, daemon=True).start()
    d.log("monitor", "dashboard on http://localhost:8080")
    while True:
        time.sleep(15)
        print("\n" + table(summary()) + "\n", flush=True)


if __name__ == "__main__":
    main()
