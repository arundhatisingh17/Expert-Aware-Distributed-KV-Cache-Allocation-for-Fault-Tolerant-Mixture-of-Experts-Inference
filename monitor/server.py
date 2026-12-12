"""Read-only Raft monitor. No Docker socket or writes to replica volumes."""
from collections import deque
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json, socket, sqlite3, struct, threading, time
from pathlib import Path


def status(i):
    with socket.create_connection((f"172.29.85.{10+i}", 7810+i), .6) as s:
        body = b'\x01"Status"'
        s.sendall(struct.pack(">I", len(body))+body)
        with s.makefile("rb") as stream:
            n, = struct.unpack(">I", stream.read(4))
            frame = stream.read(n)
            role, *parts = json.loads(frame[1:])["status"].split()
            return dict(role=role, **{k:int(v) for k,v in (p.split("=") for p in parts)})


def entry_data(blob):
    # raft-rs Entry has varint and length-delimited fields. Field 4 is the command.
    it = iter(blob)
    def number(first):
        value = first & 127
        shift = 7
        while first & 128:
            first = next(it)
            value |= (first & 127) << shift
            shift += 7
        return value
    for first in it:
        tag = number(first)
        n = number(next(it))
        if tag & 7 == 2:
            data = bytes(next(it) for _ in range(n))
            if tag == 34 and data:
                return json.loads(data)
        elif tag & 7:
            raise ValueError("unexpected entry field")
    return {}


class Replica:
    def __init__(self, i):
        self.i = i
        self.reset()

    def reset(self):
        self.index = 0
        self.versions = {}
        self.recent = deque(maxlen=5)
        self.seen = set()
        self.conflicts = 0

    def sample(self):
        result = {"id":self.i, "role":"Unreachable"}
        try:
            result.update(status(self.i))
            db = Path(f"/db/{self.i}/node-{self.i}/raft.db")
            with closing(sqlite3.connect(db.as_uri()+"?mode=ro", uri=True, timeout=.3)) as conn:
                conn.execute("BEGIN")
                result["last"] = conn.execute("SELECT coalesce(max(idx),0) FROM log").fetchone()[0]
                if result["committed"] < self.index:
                    self.reset()
                # Committed prefixes are immutable. Only replay new entries each poll.
                for idx, raw in conn.execute("SELECT idx,entry FROM log WHERE idx>? AND idx<=? ORDER BY idx",
                                              (self.index,result["committed"])):
                    if idx != self.index+1:
                        raise ValueError("missing log prefix")
                    edit = entry_data(raw).get("Write")
                    if edit and edit["request_id"] not in self.seen:
                        key = edit["key"]
                        version = self.versions.get(key,0)
                        if version == edit["expected_version"] and version < 2**63-1:
                            self.versions[key] = version+1
                            self.recent.appendleft(dict(key=key, value=edit["value"], index=idx))
                        else:
                            self.conflicts += 1
                        self.seen.add(edit["request_id"])
                    self.index = idx
                if self.index != result["committed"]:
                    raise ValueError("incomplete log")
                result.update(recent=list(self.recent), conflicts=self.conflicts)
            # Only gateways invoked inside this container have a local outbox here.
            gateway = db.parent.parent / "gateway.db"
            if gateway.exists():
                with closing(sqlite3.connect(gateway.as_uri()+"?mode=ro", uri=True, timeout=.3)) as conn:
                    conn.row_factory = sqlite3.Row
                    result["pending"] = [dict(row) for row in conn.execute(
                        "SELECT key,value FROM pending ORDER BY rowid DESC LIMIT 5")]
        except Exception as exc:
            result["error"] = type(exc).__name__
        return result


snapshot = b'{}'
def poll():
    global snapshot
    replicas = [Replica(i) for i in (1,2,3)]
    with ThreadPoolExecutor(3) as pool:
        while True:
            rows = list(pool.map(Replica.sample, replicas))
            snapshot = json.dumps(dict(nodes=rows, time=time.time())).encode()
            time.sleep(2)


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/":
            data, mime = Path(__file__).with_name("index.html").read_bytes(), "text/html; charset=utf-8"
        elif self.path == "/status":
            data, mime = snapshot, "application/json"
        else:
            return self.send_error(404)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Cache-Control","no-store")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self,*args):
        pass


if __name__ == "__main__":
    threading.Thread(target=poll,daemon=True).start()
    ThreadingHTTPServer(("0.0.0.0",8787), Handler).serve_forever()
