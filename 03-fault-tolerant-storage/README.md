# Fault-Tolerant Storage

Replicated storage that keeps serving requests while back-ends and keepers join, leave and crash.

**Status:** Not started

## Goal

- Survive up to hundreds of back-ends joining and leaving, with no data loss while at least three are online.
- Multiple keepers that track back-end and keeper membership and migrate data.
- Log-based list storage so concurrent appends and removes stay consistent.
- Previous behavior and tests still pass, including with a single back-end.

## Checklist

- [ ] Log-based representation of values
- [ ] Replication across back-ends
- [ ] Membership tracking and data migration
- [ ] Multiple keepers
- [ ] Test harness that spawns and kills processes
- [ ] Design write-up

## Design

To be written.

## Run

To be written.
