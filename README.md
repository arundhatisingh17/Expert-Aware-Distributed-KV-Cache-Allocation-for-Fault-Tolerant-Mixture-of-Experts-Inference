# Edge Raft Store

A Rust key-value store for clients that lose connectivity. A Raspberry Pi 5 queues edits in SQLite, then sends them to a three-node Raft cluster when the connection returns.

[Run the demo](#run-the-demo) · [Connect a Pi](DOCKER.md) · [Tests and measurements](#tests-and-measurements) · [Code guide](#code-guide)

### What to try

- **Disconnect a client.** Queue an edit and watch it move from pending to committed when the client reconnects.
- **Edit the same key twice offline from different clients.** Compare the stale version with the committed value before resolving the conflict.
- **Lose a reply.** The integration tests retry a committed request and check that its ID prevents a second write.

The repository also contains a [research design](#research-design) for expert-aware cache placement in mixture-of-experts inference. The measurements below cover the storage system. The [roadmap](EDGE_RAFT_PLAN.md) tracks the proposed inference experiments.

## What happens when the Pi goes offline?

Imagine the Pi records `milk = fresh` while its tunnel is down. A connected client writes `bread = baked`. Bread can commit first because the three Docker voters still communicate. Milk stays on the Pi until the gateway retries. If someone else creates milk first, the version check preserves their value and reports a conflict.

```mermaid
flowchart LR
    subgraph Pi["Raspberry Pi 5"]
        CLI["Edge client"] --> Queue[("SQLite outbox")]
        Queue --> Retry["sync or worker"]
    end
    subgraph Mac["Docker on one Mac"]
        Retry -->|SSH tunnel| Entry["Node 3 client endpoint"]
        Entry -->|Follow leader hints| A["Node 1 · example leader"]
        A <-->|Raft| B["Node 2"]
        A <-->|Raft| C["Node 3"]
        A --- D1[("SQLite 1")]
        B --- D2[("SQLite 2")]
        C --- D3[("SQLite 3")]
        D1 -.-> Monitor["Read-only dashboard"]
        D2 -.-> Monitor
        D3 -.-> Monitor
    end
```

Node 3 runs both the Pi endpoint and a voting replica. Any voter can become leader. The Pi is a client. If Node 3 goes down, the other two voters can still commit, but the Pi must wait for its endpoint to return.

## Run the demo

From the repository root, use Docker with Compose v2. The first build compiles Rust and the protobuf schemas. The cluster uses the private subnet `172.29.85.0/24` and publishes ports 7900 and 8787 on localhost.

```sh
docker compose build node1
docker compose up -d
docker compose exec -T node1 edge status
```

Allow a few seconds for election. Look for one leader and two followers. Open the [local dashboard](http://127.0.0.1:8787) to see roles, terms, commit indexes and the five latest successful writes per replica. It refreshes every two seconds. A Pi edit is invisible here until it reaches the cluster.

### Watch a pending edit become committed

Run this on a demo cluster. A fresh key makes the example repeatable. The first two commands after the key assignment operate only on Node 1’s local gateway.

```sh
key="milk-$(date +%s)"
docker compose exec -T node1 edge enqueue "$key" fresh --expect 0
docker compose exec -T node1 edge pending
docker compose exec -T node1 edge sync
docker compose exec -T node2 edge get "$key"
```

The first write expects an absent key at version 0. After sync, the quorum-backed read should return `fresh` at version 1. **Sync drains all pending edits in that gateway.** For an isolated run, use a separate gateway directory as shown below.

### Reproduce an edit conflict

Use two independent outboxes. Both clients expect to create the same key. The second client reaches Raft first.

```sh
key="fruit-$(date +%s)"
docker compose exec -T -e EDGE_DIR="/tmp/$key" node1 edge enqueue "$key" apples --expect 0
docker compose exec -T -e EDGE_DIR="/tmp/$key" node2 edge put "$key" oranges --expect 0
docker compose exec -T -e EDGE_DIR="/tmp/$key" node1 edge sync
docker compose exec -T node3 edge get "$key"
```

The delayed edit returns `conflict`. The key remains `oranges` at version 1. To choose apples deliberately, review the current value and submit a new request expecting version 1. The temporary outboxes in this example disappear when the containers are replaced.

Use `docker compose stop` to stop the demo. Each voter’s log lives in a separate named volume. Removing those volumes deletes the persisted cluster state.

## How a write survives a lost reply

```mermaid
sequenceDiagram
    participant G as Gateway
    participant Q as SQLite outbox
    participant L as Leader
    participant F as Follower
    G->>Q: Save edit and stable request ID
    Q-->>G: Local transaction committed
    G->>L: Submit edit
    L->>L: Persist log entry
    L->>F: AppendEntries
    F-->>L: Persisted
    L->>L: Majority reached, commit and apply
    L--xG: Reply lost
    G->>L: Retry the same request ID
    L->>L: Apply retry and find original outcome
    L-->>G: Original result
    G->>Q: Save outcome and remove pending edit atomically
```

The diagram shows the first follower to acknowledge. The leader also replicates to the other voter. Each replica applies committed commands in log order. It checks the request ID before the expected version. A duplicate with the same payload returns its first result. Reusing the ID for a different payload is rejected.

A committed command can produce a conflict. Consensus establishes the order of attempts. The state machine checks whether each attempt can change the value. On restart, replay of the committed prefix rebuilds the values and deduplication records.

| Operation | What it tells you |
|---|---|
| `enqueue` / `pending` | What this gateway saved locally. One pending edit per key is allowed. |
| `put` / `sync` / `worker` | Submit immediately, drain once, or poll and retry automatically. |
| `get KEY` | A read ordered through the Raft log. Requires a majority and adds a log entry. |
| `local ID KEY` | One replica’s applied value, which may lag behind the leader. |
| `cached KEY` / `history` | A gateway’s last observation, pending edit and recorded outcomes. |

## Elections and failure behavior

The Rust adapter advances raft-rs every 60 ms. Heartbeats occur every two ticks. A follower that misses leader contact for 10–19 ticks checks support with a pre-vote. A candidate then advances its term, votes for itself and requests votes. Two votes elect a leader. Voters check log freshness and grant at most one vote per term.

| Failure | Observable behavior |
|---|---|
| One follower stops | The leader can commit with the remaining voter. The returning follower catches up. |
| Leader stops | The remaining pair can elect a replacement. Clients retry with the original ID. |
| Two voters stop | No new quorum commit. A timed-out edit stays pending until its outcome is known. |
| Pi tunnel closes | The Pi can keep queuing. Docker clients can still reach the voters. |
| Docker host fails | All three voters are unavailable because they share one machine. |

## Research design

The store’s key-value pairs are application data. A transformer’s **KV cache** holds attention keys and values for past tokens. The proposed scheduler would use Raft to track ownership of cache blocks while workers hold the tensors in local memory.

```mermaid
flowchart TD
    P["Prompt and model revision"] --> S["Estimate expert usage from earlier requests"]
    S --> A["Worker 1 proposal"]
    S --> B["Worker 2 proposal"]
    S --> C["Worker 3 proposal"]
    A & B & C --> Rank["Reject infeasible plans and rank estimated cost"]
    Rank --> R{"Raft reservation accepted?"}
    R -->|Stale pool revision| S
    R -->|Yes| M["Worker confirms physical allocation"]
    M --> T["Attention using local paged KV cache"]
    T --> Gate["Learned Top-2 router"]
    Gate --> Local["Local expert"]
    Gate --> Remote["Remote expert via activation transfer"]
    Local & Remote --> Sum["Combine weighted outputs"]
    Sum --> More{"More tokens?"}
    More -->|Yes| T
    More -->|No| Done["Commit completion and release ownership"]
```

This illustrates one possible routing outcome. The scheduler predicts locality once per placement decision. The model still chooses the actual experts for each token at each MoE layer. A remote expert receives the token’s hidden representation and returns its output. Attention retains the KV cache on its worker.

### One request, three proposals

With 16 tokens per block, a 33-token prompt needs three logical blocks. A worker holding a compatible 32-token prefix needs only one new block. Another worker may have more free memory or host more frequently selected experts. Compare queue delay, uncached prefill time, cache transfer cost and expected expert traffic before reserving anything.

Only the winning plan requests blocks. If two schedulers compete for the same exclusive block, the replicated state machine checks the pool revision and current ownership. A stale request must replan. Workers must reject obsolete ownership epochs. If a worker loses its tensors, recovery still requires retained inputs and token history or a separate tensor copy.

The [experiment plan](EDGE_RAFT_PLAN.md) compares round robin, least loaded, prefix-aware and expert-aware placement. The key test is whether lower activation traffic offsets prediction and consensus costs. Compare identical model outputs, network bytes, time to first token, inter-token latency and recovery time. No inference performance results are available yet.

## Tests and measurements

Native builds use Rust 1.100, Cargo, a C compiler, `protoc` and Python 3. SQLite is bundled through rusqlite. The integration harness launches temporary processes on loopback ports with isolated data directories.

```sh
cargo test --locked
cargo build --locked
python3 tests/cluster.py --bench
```

The harness kills the leader, retries a lost reply, removes quorum, restarts the voters and checks worker delivery and catch-up. A physical Pi also synchronized queued edits through the SSH tunnel. The following measurements come from one earlier debug run on Apple Silicon using three local Rust processes.

| Pending edits | Time from launching sync to exit |
|---:|---:|
| 10 | 0.024 s |
| 100 | 0.202 s |
| 1,000 | 1.893 s |

The harness seeded distinct keys directly into SQLite before timing. The cluster was already reachable. These figures exclude network restoration, election and Pi hardware latency.

## Code guide

| Path | Responsibility |
|---|---|
| [src/main.rs](src/main.rs) | CLI, leader discovery, gateway forwarding and retries |
| [src/lib.rs](src/lib.rs) | SQLite outbox, version checks and deduplication |
| [src/node.rs](src/node.rs) | TCP transport, Raft ticks, persistence and application of committed entries |
| [src/wire.rs](src/wire.rs) and [proto](proto) | Vote and heartbeat messages generated with Prost. Log replication uses raft-rs protobufs. |
| [monitor](monitor) | Read-only Python monitor and browser dashboard |
| [tests/cluster.py](tests/cluster.py) | Failure experiments and queue replay benchmark |
| [DOCKER.md](DOCKER.md) | Container setup, Pi tunnel and follower recovery test |

## Operating limits

Use a trusted private network. The application protocol has no built-in authentication or encryption. Keep the published endpoints on loopback and use SSH for the Pi. Membership is fixed at three voters. The CLI limits combined key and value size to 20,000 bytes. Logs, request history and deduplication records grow without compaction.
