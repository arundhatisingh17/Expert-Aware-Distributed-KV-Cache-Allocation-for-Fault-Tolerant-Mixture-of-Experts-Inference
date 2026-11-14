# Distributed Systems

Four systems built from scratch in Rust, each one a step up in difficulty: remote storage over RPC, a horizontally scalable service, fault-tolerant replication, and a capstone system.

## Projects

| # | Project | Focus | Status |
|---|---|---|---|
| 01 | [Key-value storage over RPC](01-kv-rpc-storage) | gRPC server and reconnecting client for a key-value and list store with a logical clock | Not started |
| 02 | [Scalable microblog](02-scalable-microblog) | Stateless front-ends over partitioned storage back-ends, clock synchronization | Not started |
| 03 | [Fault-tolerant storage](03-fault-tolerant-storage) | Replication and data migration while nodes join, leave and crash | Not started |
| 04 | [Capstone system](04-capstone-system) | Self-chosen system with design doc and evaluation | Not started |

Plan and daily schedule: [docs/PLAN.md](docs/PLAN.md)

## Stack

Rust, tokio, tonic (gRPC), protobuf.

## Layout

```
.
├── 01-kv-rpc-storage/
├── 02-scalable-microblog/
├── 03-fault-tolerant-storage/
├── 04-capstone-system/
└── docs/
```

Each project folder has its own README covering design, how to run it, and how it is tested.
