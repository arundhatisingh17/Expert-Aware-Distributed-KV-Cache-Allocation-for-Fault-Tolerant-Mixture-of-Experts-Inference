# Plan

One project per day where the scope allows. Larger projects take several days.

| Day | Work | Done when |
|---|---|---|
| 0 | Install Rust (rustup), confirm `protoc`, set up workspace, get starter crate | `cargo build` passes |
| 1 | 01: RPC server wrapping a `Storage` implementation, lazy reconnecting client | provided tests pass, client recovers after server restart, under 100 ms per call |
| 2 | 02: bin storage client (key-prefix escaping, bin to back-end mapping), keeper with clock sync | bin isolation tests pass, clock never decreases across calls 3 s apart |
| 3 | 02: microblog front-end (sign up, post, follow, home timeline, ordering) | all front-end behaviors work, front-end safe to kill at any time, write-up done |
| 4 | 03: log-based list storage, replication design | design written, single-backend case passes |
| 5 | 03: keeper tracks back-end membership, migrates data on join and leave | no data loss with 3+ back-ends under joins and leaves |
| 6 | 03: multiple keepers, process-killing test harness, write-up | all earlier tests plus kill tests pass |
| 7 | 04: choose system, write 1-2 page design with evaluation plan | design reviewed |
| 8-10 | 04: implement and benchmark | evaluation runs with real numbers |
| 11 | 04: write-up, root README final pass | repo reads cleanly in 30 seconds |

## Open items

- **Starter code.** The labs ship with an instructor-provided crate (`tribbler`) and tests through GitHub Classroom. Either get access to it, or recreate the interfaces from the spec.
- **Public visibility.** The repo is public. The course collaboration policy says not to make code available to others, so check with the instructor before pushing lab solutions, and never commit instructor-provided files.
- **Toolchain.** Rust is not installed on this machine yet.
