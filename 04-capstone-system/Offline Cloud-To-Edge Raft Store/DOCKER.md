# Three Docker voters and an offline Pi client

Run these from either crate directory. Docker Desktop needs the 172.29.85.0/24 subnet free. Only node 3 publishes a port, restricted to host loopback. The containers share a failure domain, so loss of the Docker host stops the whole cluster.

```sh
docker compose build node1
docker compose up -d --pull never
docker compose exec -T node3 edge status
docker compose exec -T node1 edge put bread baked --expect 0
docker compose exec -T node2 edge get bread
```

Wait a few seconds after launch for election. Each voter owns its named volume mounted at /data and its SQLite database at /data/node-ID/raft.db. The log, term, vote and commit index survive container replacement. Keep each ID with its original volume. Use `docker compose down` to stop and remove containers while keeping volumes. Avoid the -v flag.

## Pi setup

Use the standalone edge-raft-store crate on the Pi. Native builds need Rust 1.100, a C toolchain and protoc (protobuf-compiler on Debian). Run `cargo build --release --locked`. The Pi acts as an offline gateway outside the three voters. From the Pi, open a tunnel to an authorized SSH account on the Docker host, substituting its username and hostname.

```sh
ssh -NT -o ExitOnForwardFailure=yes -L 127.0.0.1:7900:127.0.0.1:7900 USER@DOCKER_HOST
```

In another Pi shell, keep the same persistent directory across restarts. Enqueue works even before the tunnel opens.

```sh
export EDGE_GATEWAY=127.0.0.1:7900 EDGE_DIR="$HOME/.edge-pi"
bin=target/release/edge-raft-store
$bin enqueue milk fresh --expect 0
$bin pending
$bin sync
$bin history
$bin get bread
$bin worker
```

Node 3 accepts read/write frames and follows leader hints internally. Only put, get, sync and worker use EDGE_GATEWAY. Run status and local inside the cluster. The worker retries while running. Reopen the SSH tunnel after a disconnect. If node 3 fails, the Pi can keep queuing until node 3 returns, even when the other voters have quorum. The endpoint has no application authentication. Keep it private.

## Observe failure handling

Native host build and smoke test (temporarily stops one demo follower, writes a unique test key and restarts the follower):

```sh
cargo build --locked
sh docker-smoke.sh
```

Each 60 ms tick advances raft-rs. The leader sends heartbeats every two ticks. Followers use randomized election timeouts of 10–19 ticks. A pre-vote checks support before increasing the term, voting for self and requesting votes from peers. Two votes win. The protobuf adapters in src/wire.rs encode requests, replies and heartbeat acknowledgments. AppendEntries uses raft-rs's own protobuf. The SQLite connection lives in the process.

Failed sends notify raft-rs. A missing follower remains a voter. The leader continues heartbeats, advances commits with the other voter and repairs the returning follower's log. With neither follower responding, quorum checks eventually demote the leader. A timeout leaves delivery uncertain. Retry the original ID via sync.

## Live database monitor

Run `docker compose up -d monitor` from this directory and visit http://127.0.0.1:8787. Use `docker compose stop monitor` to stop only the dashboard. It polls Status and replays the committed SQLite log from read-only volume mounts every two seconds. Each node displays up to five successful writes in reverse log order and up to five pending edits if a local gateway database is present. The monitor assumes the current fixed three-node network and uncompacted logs. It exposes committed values to local users and cannot see offline Pi edits.
