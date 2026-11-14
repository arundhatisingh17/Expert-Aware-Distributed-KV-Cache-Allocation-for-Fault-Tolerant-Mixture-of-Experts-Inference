# Scalable Microblog

A microblog (sign up, post, follow, home timeline) split into stateless front-ends and a partitioned storage layer that scales by adding back-ends.

**Status:** Not started

## Goal

- Bin storage: many named key-value stores mapped onto a finite set of back-ends through key prefixes.
- Keeper process that coarsely synchronizes a logical clock across back-ends.
- Front-ends hold no state and can be killed at any time without corrupting storage.
- Posts ordered by logical clock with per-user order and causality preserved.
- Writes commit in a single RPC where possible, with no read-modify-write races.

## Checklist

- [ ] Bin storage client and key escaping
- [ ] Keeper and clock synchronization
- [ ] Front-end: sign up, list users, post, follow and unfollow, home timeline
- [ ] Concurrency and kill-at-any-time tests
- [ ] Design write-up

## Design

To be written.

## Run

To be written.
