# Key-Value Storage over RPC

A key-value and list store exposed over gRPC, with a client that implements the same interface as the local store and reconnects after a server restart.

**Status:** Not started

## Goal

- Server wraps an existing `Storage` implementation (strings, lists, strictly increasing logical clock) in a gRPC service.
- Client implements the same `Storage` trait and forwards every call.
- Client connects lazily, returns an error when the server is down, and works again when it returns, without being recreated.
- Under 100 ms RPC overhead per call.

## Checklist

- [ ] `serve_back`: serve with graceful shutdown and a ready signal
- [ ] `new_client`: lazy connection, persistent channel
- [ ] Error behavior when the server is down and after it returns
- [ ] Tests, including server restart
- [ ] Manual test with a CLI client

## Design

To be written.

## Run

To be written.
