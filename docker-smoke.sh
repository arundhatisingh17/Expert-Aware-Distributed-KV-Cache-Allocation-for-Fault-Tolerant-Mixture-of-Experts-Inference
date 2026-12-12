#!/bin/sh
# Run against this demo cluster only. Temporarily stops a follower.
set -eu
export EDGE_GATEWAY=127.0.0.1:7900
export EDGE_DIR="$(mktemp -d)"
bin=target/debug/edge-raft-store
key="smoke-$(basename "$EDGE_DIR")"
status=$(docker compose exec -T node3 edge status)
echo "$status"
follower=$(echo "$status" | awk '$2=="Follower" && $1!=3 {print $1;exit}')
test -n "$follower"
trap 'docker compose start "node$follower" >/dev/null' EXIT
docker compose stop "node$follower"
"$bin" put "$key" online --expect 0 | grep committed
"$bin" get "$key" | grep online
docker compose start "node$follower"
trap - EXIT
for attempt in 1 2 3 4 5 6 7 8; do
    sleep 1
    if docker compose exec -T node3 edge local "$follower" "$key" | grep online; then
        echo "PASS: Pi endpoint, majority write and follower catch-up. Client data in $EDGE_DIR"
        exit 0
    fi
done
exit 1
