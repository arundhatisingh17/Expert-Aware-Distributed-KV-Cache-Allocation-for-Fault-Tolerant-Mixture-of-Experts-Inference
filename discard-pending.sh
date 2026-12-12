#!/bin/sh
# Discard a local, unsent Node 1 edit. Stop any concurrent sync worker first.
set -eu
key=${1:?Usage: sh discard-pending.sh KEY [REQUEST_ID]}
docker run --rm -i --network none --mount type=volume,src=edge-raft_one,dst=/data python:3.13-alpine python - "$key" "${2:-}" <<'PY'
import sqlite3, sys
key, request_id = sys.argv[1:]
with sqlite3.connect("file:/data/gateway.db?mode=rw", uri=True) as db:
    if not request_id:
        row = db.execute("SELECT request_id, value FROM pending WHERE key=?", (key,)).fetchone()
        print("Preview only:", row or "No pending edit")
    else:
        cursor = db.execute("DELETE FROM pending WHERE key=? AND request_id=?", (key, request_id))
        if cursor.rowcount != 1:
            sys.exit("No matching pending edit. Nothing changed.")
if request_id:
    print("Discarded pending edit:", key)
PY
