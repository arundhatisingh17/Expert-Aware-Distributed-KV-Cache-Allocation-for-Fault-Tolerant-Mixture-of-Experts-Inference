# Recording script · From offline edits to distributed inference

**Target length** — 5 minutes. Record the opening and database segment with the current project. Record the inference scenes after completing the corresponding [plan steps](EDGE_RAFT_PLAN.md). Bracketed text is a cue to replace with evidence from the recorded run.

## Before recording

- Open the [dashboard](http://127.0.0.1:8787), one Mac terminal in the project directory, a separate tunnel terminal and a Pi shell. Hide personal addresses, usernames and authentication prompts.
- On the Mac, run `docker compose ps` and `docker compose exec -T node3 edge status`. Confirm one leader and two followers. Leave the monitor running.
- Use a dedicated Pi demo outbox. Stop any demo worker using that directory. Close only the forwarding tunnel. Keep the Pi shell connected.
- Choose a fresh suffix for each take. Use the same suffix in both shells. The examples use `take01`.
- For the final cut, prepare a fixed checkpoint, tokenized 33-token input, two reusable full prefix blocks on one worker, a saved baseline run and a results chart. Rehearse the failure and restore the worker. Use the run’s actual winner and measured timings.

## 0:00–0:25 · Introduce the question

**Show** the Pi, then the three Docker nodes on the dashboard.

**Say** “This Raspberry Pi sends requests to three Raft replicas running on my Mac. I started with a simple problem. What happens to a write when the Pi loses its connection? Then I used the same coordination mechanism to ask a second question. Where should a model keep its attention cache when different machines host different experts?”

For a recording of the current store alone, end the introduction after the first question.

## 0:25–1:15 · Make an offline edit

**Pi shell**

```bash
export EDGE_DIR="$HOME/.edge-demo" EDGE_GATEWAY=127.0.0.1:7900
take=take01
~/edge enqueue "milk-$take" fresh --expect 0
~/edge pending
```

**Say** “The Pi saved this edit in SQLite and gave it a request ID. It expects a new key at version zero. The cluster hasn’t seen it yet.”

**Mac shell**

```bash
take=take01
docker compose exec -T node1 edge put "bread-$take" baked --expect 0
```

**Show** bread appearing on all three replicas. Pause for the dashboard refresh.

**Say** “Only the Pi’s tunnel is down. The three voters can still reach one another, so bread commits while milk waits.”

**Tunnel terminal on the Mac** — set PI_HOST to your usual SSH destination before recording. Keep this command running. Cut authentication from the video.

```bash
ssh -NT -o ExitOnForwardFailure=yes -R 127.0.0.1:7900:127.0.0.1:7900 "${PI_HOST:?Set PI_HOST to your Pi SSH destination}"
```

**Pi shell**

```bash
~/edge sync
~/edge pending
~/edge get "bread-$take"
```

**Say** “The same request ID now has a committed result. Milk appears on the replicas, the queue is empty, and the Pi can read bread.”

**Current-project cut** — stop here or use the optional conflict scene below. For the inference recording, continue.

## 1:15–2:00 · Show the cache

**Show** the token count and block table. Highlight the two complete blocks and the final token.

**Say** “The database stores named values. The transformer’s KV cache holds attention tensors. Here, each block has room for 16 tokens. This prompt has 33, so it needs three logical blocks. One worker already has the first 32 tokens cached for this model. It can reuse two blocks and allocate just one more.”

**Show** the mapping from logical positions to physical block IDs. Label simulated memory explicitly if using the allocator simulator.

## 2:00–2:50 · Compare placements

**Show** all three candidate rows for the same request. Point to queue delay, prefix hits and estimated remote expert traffic. Toggle the expert term off and on with the same starting state.

**Say** “Each worker proposes a placement. These are estimates, so we haven’t allocated three copies of the cache. Without the expert estimate, the scheduler picks [worker]. With it, the scheduler picks [worker]. The deciding factor here is [observed cost difference].”

If both policies agree, say “Both policies picked the same worker here. The expert estimate wasn’t large enough to change the ranking.”

**Show** the committed reservation, epoch and unchanged free counts on the losing workers.

**Say** “Raft records who owns the reservation. The tensors stay on the compute worker.”

## 2:50–3:30 · Follow one token

**Show** prefill completing, then freeze one decode step. Highlight the two selected experts, their weights and any remote call.

**Say** “The placement policy predicted which experts might be useful. Now the learned router chooses [expert IDs] for this token. Their outputs are combined using these weights. The workers send activations directly. There’s no Raft vote for each token.”

**Show** the reference comparison and measured remote bytes. Identify whether prefill and decode run together or separately in this take.

## 3:30–4:20 · Lose a worker

**Show** a longer deterministic request. Stop the selected compute service using its verified Compose service name. Keep the three voters running. Capture the old epoch, reassignment, cache rebuild and resumed output. Restart the stopped service after the take.

**Say** “This worker held the attention cache. The replicas still know the assignment, but the tensors disappeared with the worker. The scheduler assigns a new owner and increments the epoch. The replacement rebuilds the cache from saved tokens.”

**Show** the measured recovery interval and comparison with the uninterrupted reference. If recovery fails, show the failure and identify the last completed step. Never present a replay as live recovery.

## 4:20–5:00 · Give the result

**Show** a single chart comparing the policies on the same workload. Label the hardware, sample count and units.

**Say** “On [workload], the prefix-aware baseline moved [A] bytes per request. Expert-aware placement moved [B]. Median time to first token changed from [C] to [D] milliseconds. Reservations took [E] milliseconds at the median. The biggest limitation was [observed limitation]. These workers shared one Mac, so the result applies to this setup.”

**Close** “The next experiment is to repeat this across separate machines and see whether the extra network cost changes the decision.”

## Optional 30-second insert · Same-key conflict

With the tunnel closed, use a fresh suffix in both shells. Keep the dedicated demo outbox settings from above.

**Pi** — `~/edge enqueue "fruit-$take" apples --expect 0`

**Mac** — `docker compose exec -T node1 edge put "fruit-$take" oranges --expect 0`

Reopen the tunnel. On the Pi run `~/edge sync`, then `~/edge get "fruit-$take"`.

**Say** “Both edits expected version zero. Oranges committed first, so the Pi’s edit returns a conflict. The original value stays visible and I can decide what to do next.”
