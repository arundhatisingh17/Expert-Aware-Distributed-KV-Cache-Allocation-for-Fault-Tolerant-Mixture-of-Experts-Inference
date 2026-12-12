# Offline cloud-to-edge Raft store

Three Rust processes agree on the order of edits to a versioned checklist. A separate SQLite gateway accepts work while disconnected. Each key starts at version 0 with no value.

```text
CLI → gateway.db (pending, cache, outcomes) → elected leader
                                               ├─ follower
                                               └─ follower
Each voter has its own raft.db (log, term, vote, commit index).
```

## Run it on one Mac

Use Rust 1.100 and Python 3 for the integration harness. From the same project directory in each terminal, run `cargo build --locked`. Then start one command per terminal.

```sh
target/debug/edge-raft-store node 1
target/debug/edge-raft-store node 2
target/debug/edge-raft-store node 3
```

In a fourth terminal, use fresh data for this example. Leave the worker stopped so you control when the edge reconnects.

```sh
bin=target/debug/edge-raft-store
$bin status
$bin put milk fresh --expect 0
$bin enqueue milk edge --expect 1
$bin cached milk
$bin pending
EDGE_DIR=.edge/cloud $bin put milk cloud --expect 1
$bin sync
$bin history
$bin get milk
$bin put milk edge --expect 2
$bin local 1 milk
```

The first put prints pending, then committed at version 1. The queued edge edit waits while a separate cloud gateway updates milk to version 2. Sync reports conflict and preserves both the attempted edit and observed value in history. The final put demonstrates explicitly choosing the edge value after reviewing version 2. It succeeds at version 3 if nobody else changed the key. Use a fresh key on repeat runs.

Run `$bin worker` in another terminal for automatic delivery. It polls every second and retries with bounded backoff. Ctrl-C stops each process. Restart with the same IDs and directories. EDGE_DIR defaults to .edge relative to the working directory. Use the same absolute EDGE_DIR across terminals if working from different directories. A gateway permits one pending edit per key. A preexisting database with duplicate pending keys needs manual reconciliation before the unique index can be created.

| Reachable voters | Behavior |
|---|---|
| 3 | One leader handles proposals. Followers catch up asynchronously. |
| 2 | A majority can elect a replacement and commit. |
| 1 | No new quorum decision. Local replica reads may be stale. |
| 0 | Gateway can enqueue edits, inspect pending work and read cached observations. |

## Follow one write through the code

1. In src/main.rs, enqueue saves locally and put also attempts delivery. Outbox::put in src/lib.rs generates a 128-bit random ID inside SQLite. The CLI prints pending after the local transaction commits. Losing a network reply leaves the command available for retry.
2. submit follows leader hints and tries other voters. In src/node.rs, run passes a proposal to raft-rs. The per-attempt token associates a TCP connection with a log entry. The durable request ID identifies the logical edit across attempts.
3. raft-rs handles elections, heartbeats, log matching and majority commit. The adapter follows its single_mem_node example. The drain function saves changed entries and persistent Raft state before sending acknowledgments. On restart restore loads the log into MemStorage and the apply loop replays the committed prefix.
4. Machine::apply checks the request ID first. A repeat returns its original result, even if the key has changed since then. A new request with the current version increments it once and stores the value. A stale expectation records a conflict and leaves the key untouched. Every replica runs the same rules in log order.
5. Outbox::finish records the result, refreshes the cache and removes the pending edit in one local transaction. A timeout is ambiguous. Use sync with the original ID to learn the outcome.

## Why Raft works here

Each term is a numbered election period. Followers reset their election timers on valid leader contact. After a randomized timeout a voter checks support with a pre-vote, then campaigns in a higher term. A voter grants at most one vote per term and requires a candidate whose last log term and index are at least as up to date as its own. Two votes elect a leader. Any two majorities overlap, so two candidates cannot both win the same term.

The leader sends entries with the previous index and term. A mismatch makes the leader back up to a shared prefix and replace a divergent uncommitted suffix. Once a majority durably stores a current-term entry, the leader can advance its commit index through that entry, including earlier entries. Followers learn the commit index on subsequent messages. The election restriction preserves committed entries across leadership changes. A disconnected former leader cannot commit alone.

get uses a replicated read command, which costs a log entry but orders the read with writes. local reads one replica without quorum. cached reads the gateway's last observation and shows pending work separately.

## Verify

```sh
cargo test --locked && cargo build --locked && python3 tests/cluster.py --bench
```

The harness selects ephemeral loopback ports and temporary storage. It kills the leader, checks another write, simulates delayed edge delivery during a cloud change, discards a network response, retries the ID, removes quorum, restarts all voters and checks worker delivery and catch-up. It simulates disconnection through deferred delivery and stopped processes. It does not emulate a WAN partition.

One debug run on Apple Silicon macOS with three local processes and bundled SQLite took 0.024 s for 10 edits, 0.202 s for 100 and 1.893 s for 1,000. Each batch used distinct keys seeded directly into SQLite. Timing covers launching sync through its exit against an already available cluster, excluding seeding, election and network restoration.

## Deployment limits

Fixed voter IDs 1, 2, 3 correspond in order to EDGE_PEERS, a comma-separated list of three IP:port pairs defaulting to 127.0.0.1 ports 7811–7813. Use the same list everywhere and one persistent directory per instance. The transport assumes trusted peers and clients, with no authentication or encryption. Keep it on loopback for the demo. Private networking, supervision, Pi and VM deployment still need verification. Logs, results and history grow without compaction. The CLI limits combined key and value size to 20,000 bytes. Snapshotting, retention and read optimization remain open.

See [Docker and Pi setup](DOCKER.md) for the container cluster. Native builds now require protoc.
