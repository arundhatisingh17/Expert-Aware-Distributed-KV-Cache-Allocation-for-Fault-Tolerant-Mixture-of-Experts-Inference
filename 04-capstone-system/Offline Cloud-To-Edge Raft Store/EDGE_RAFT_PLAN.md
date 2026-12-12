# Expert-aware KV cache placement for distributed MoE inference

**Research question** — Can predicted expert usage improve placement of the attention worker and its KV cache enough to offset scheduling and consensus costs?

**Start here** — Build the single-process allocator in Step 1. Keep the working store as the baseline. Use the [recording script](DEMO_SCRIPT.md) to see what each milestone needs to demonstrate.

## Current system

Three Rust voters run in Docker on one Mac. Each stores its Raft log in SQLite. The Raspberry Pi 5 runs an ARM64 gateway with a separate SQLite outbox. It reaches Node 3 over a reverse SSH tunnel. The Pi has successfully synchronized edits. Closing that tunnel disconnects the client while all three voters can still communicate.

The [dashboard](http://127.0.0.1:8787) shows committed database writes. The inference work below is planned. The store’s string keys and values are distinct from the attention key and value tensors cached by a transformer.

## Execution checklist

### Step 1 · Build a paged KV cache simulator

- [ ] Create `inference/allocator.py` and `inference/test_allocator.py`. Start with three simulated workers, 100 blocks each and 16 tokens per block. These are adjustable demo settings.
- [ ] Give each worker a free list and a block table mapping request ID and logical block number to a physical block ID. Allocate on demand, append tokens, release blocks and reject insufficient capacity without partial allocation.
- [ ] Share complete prefix blocks only for matching model revision, tokenizer and preceding token sequence. Count references. Copy a shared block before modifying it.
- [ ] Run `python3 -m unittest discover -s inference`. Cover empty input, 16 versus 17 tokens, fragmented space, exhaustion, cancellation, double release and shared-prefix isolation.

**Pass when** a 33-token prompt occupies three blocks, can reuse two full matching blocks, and releases all unreferenced blocks. Save the block table before and after release.

### Step 2 · Compare three candidate placements

- [ ] Create `inference/scheduler.py`. Ask each worker for a read-only proposal containing its ID, capacity revision, free blocks, reusable blocks, queue estimate and available experts. Show unavailable workers explicitly.
- [ ] Subtract prefix hits from needed blocks. Reject infeasible plans and queue the request if none fit. Break ties by worker ID. Allocate only on the winner.
- [ ] Implement round robin, least loaded and prefix-aware baselines. Replay the same seeded request trace through each. For a 33-token request with two reusable blocks, check that the winner reserves only one new block.

**Pass when** ranking proposals changes no worker state and the two losing workers keep their original free lists.

### Step 3 · Reserve through Raft

- [ ] Extend `src/lib.rs` with typed reserve and release commands. Start with a replicated pool of logical block IDs per worker. Keep physical addresses, tensors and local free lists on the workers.
- [ ] Include request ID, worker ID, expected pool revision, model revision, block IDs and ownership epoch. Check retries first. Validate and update the entire reservation in one deterministic state-machine operation. Reject stale proposals and replan.
- [ ] Update the transport and CLI to submit reservations. Wait for commit before materializing blocks. Require worker confirmation before dispatch. Reconcile interrupted operations on restart and release failed reservations through Raft.
- [ ] Test two schedulers racing for the same block, a lost acknowledgment, replay after leader replacement and loss of quorum. Reject old-epoch operations on workers.

**Pass when** exactly one competing reservation wins, retries return the same result and a restart reconstructs ownership without duplicating allocations.

### Step 4 · Establish a local MoE reference

- [ ] Build a tiny CPU PyTorch transformer in `inference/moe.py` with causal attention, a trainable router, three feed-forward experts and normalized Top-2 weights. Fix the seed and save the checkpoint. Label random weights as a correctness fixture.
- [ ] Run prompt prefill followed by token-by-token decode. Compare paged attention with a contiguous cache on identical inputs. Trace selected experts, routing weights and cache growth per layer.
- [ ] Check that weights sum to one and outputs agree with a direct weighted sum. Test a decode step crossing a block boundary.

**Pass when** cached logits match full recomputation within documented tolerances and only selected experts execute for each token.

### Step 5 · Distribute expert execution

- [ ] Add three CPU worker services alongside the voters. Assign one expert to each worker and make attention available on each. Keep inference traffic separate from the Raft transport.
- [ ] Define protobuf RPCs for proposals, dispatch, expert execution and release. Include request, layer, token position, checkpoint and epoch. Send activations directly between workers and aggregate outputs in the original token order.
- [ ] Add a Pi request client and a separate private inference endpoint. Start with a Mac client for comparison. Verify requests reach the intended workers.

**Pass when** the same checkpoint produces matching local and distributed logits on a fixed trace. Count actual bytes sent for activations and returned results.

### Step 6 · Add expert-aware placement

- [ ] Estimate expert selection frequencies using earlier requests only. Use a documented fallback for unseen prompts. Keep the model’s learned Top-2 decisions unchanged.
- [ ] Score feasible proposals in milliseconds. Add estimated queue delay, uncached prefill time, KV transfer time and remote expert round trips. Account for prefix hits once through uncached prefill time. Avoid counting transfers that do not occur.
- [ ] Compare with the same scoring function with the expert term disabled. Log predicted versus observed expert traffic and the reason for each choice.
- [ ] Extend the dashboard with three proposal rows, the selected worker, reused and new blocks, actual remote calls and reservation epoch. Keep the existing database view separate.

**Pass when** a controlled trace changes the winning placement due to expert locality while preserving the model output. Include an inaccurate prediction case.

### Step 7 · Test recovery and split prefill from decode

- [ ] Stop the Raft leader during reservation, then separately stop a compute worker during decode. Record the two recovery paths independently. Restore the stopped services after each trial.
- [ ] Reassign with a higher epoch, fence the old owner, reload missing weights and recompute lost tensors from retained prompt and generated token IDs. Check for duplicate or missing tokens. Fail explicitly if recovery state is missing.
- [ ] Only after co-located execution passes, run prefill and decode on different workers. Transfer KV blocks directly, verify model revision and contents, then acknowledge before freeing the source.

**Pass when** recovered output matches the deterministic reference and the trace shows how long detection, reassignment and recomputation took.

### Step 8 · Evaluate and record

- [ ] Compare round robin, least loaded, prefix-aware, and expert-aware placement plus the expert-term ablation. Hold checkpoint, prompts, concurrency, seeds and worker limits constant. Include repeated prefixes, unrelated prompts and skewed expert loads.
- [ ] Warm up, repeat each configuration at least five times and save raw per-request traces and run configuration under `results/`. Report sample counts, median and p95 time to first token, inter-token delay, throughput, bytes transferred, block utilization, cache hits and recovery time.
- [ ] Measure Raft reservation latency separately. Compare against a single scheduler on the same trace. Report the cost of incorrect predictions and any regressions. Three containers on one Mac share hardware and a failure domain.
- [ ] Record the [demo](DEMO_SCRIPT.md) with one reproducible request and measured results. Label simulated, CPU and physical Pi experiments separately.

## Remaining edge-store experiments

- [x] Verify Pi SSH access, ARM64 Debian environment and a successful physical Pi sync.
- [ ] Test Pi reboot while disconnected, same-key conflict and different-key replay over the tunnel. Measure reconnection through final outcome for 10, 100 and 1,000 edits. Existing local replay timings exclude reconnection.
- [ ] Optional deployment study — run one voter on the Pi and two on private Linux VMs after checking cost. Use separate persistent directories, supervised services and an independent management route. Test a real voter partition.

## Completed foundation

See [README](README.md) for local tests and [Docker setup](DOCKER.md) for commands.

### Milestone 1 · SQLite gateway

- [x] Open the existing distributed-systems repo and inspect `04-capstone-system`. Start a self-contained Cargo crate under `04-capstone-system/edge-raft-store` if that path is free.
- [x] Run `rustc --version` and `cargo --version`. Use Rust and SQLite via `rusqlite` for the gateway outbox. SQLite gives the queue a transactional update and a restart test you can reproduce.
- [x] Define `Put { request_id, key, value, expected_version }`. Generate the request ID once. Store it with the command and reuse it on every retry.
- [x] Add two CLI commands, `enqueue KEY VALUE --expect VERSION` and `pending`. Return a request ID only after the SQLite transaction commits.
- [x] Write a restart test using a temporary database. Persist a command, close and reopen the database, and assert that the payload, expected version, and ID survive.
- [x] Run `cargo test`. Record the commands for your demo and note any open design decisions.

### Milestone 2 · Local Raft cluster

- [x] Use raft-rs. Start with the library’s example and document where the library ends and your transport, storage, and state machine begin.
- [x] Start three replicas with distinct node IDs, ports, and storage directories. Initialize membership once and prove leader election with a test command.
- [x] Implement a deterministic versioned key-value state machine. A put compares the expected version and either increments the version on success or returns a conflict. Persist or reconstruct the applied state and request results from the durable log or snapshot.
- [x] Test a successful write with one voting node stopped and a failed quorum write with two stopped. Test leader replacement and a write after failover. Expose quorum-backed reads separately from local stale reads.

### Milestone 3 · Reconnect, retry, and conflicts

- [x] Connect the outbox to the leader, redirect on leadership changes, and retry transient failures with bounded backoff. Keep pending payloads until the committed outcome is recorded locally.
- [x] Deduplicate by request ID inside the replicated state machine. Store the original result atomically with the update and check the ID before checking the expected version. A retry after a lost response must return the original result.
- [x] Start with one pending edit per key. Show the local cached value and pending edit separately, and expose conflicts for explicit user resolution.
- [x] Test three cases: restart the gateway while offline, drop a response after commit and retry the same ID, and edit the same key on both sides of a partition.
