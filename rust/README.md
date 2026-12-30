# MultDnstt Mini Rust core

Rust port of the Go `go/core` package from `multdnsttmini` (`fsdns`, `HEAD~1`;
the converted tree is the `5d1d9c3 modify smart_pool` commit).

Build and test from the repository root:

```sh
cargo build
cargo test
```

## Live data path

- Smart Resolver Pool DNS packet transport (base32 DNS names, TXT answers,
  padding, duplicate queries, query IDs and outcome reporting)
- KCP over DNS, Noise `NK_25519_ChaChaPoly_BLAKE2s` with the dnstt prologue,
  and smux v2
- SSH over a smux stream (password and unencrypted OpenSSH private key auth),
  with `direct-tcpip` channels
- clone supervisor in `Engine::start` with reconnect backoff, quarantine,
  health probes, traffic counters and graceful stop
- SOCKS5 CONNECT and UDP ASSOCIATE, HTTP CONNECT and absolute-URI proxying on
  the shared listener, plus the local udpgw TCP bridge
- mapped-DNS routing, logging, snapshots and diagnostics

The smoke test checks engine start, listener binding, the SOCKS5 greeting and
graceful stop. The end-to-end test (`tests/e2e.rs`) runs a local mock
DNS/KCP/Noise/smux/SSH server with TCP echo and udpgw, waits for a clone to
become healthy, and checks TCP CONNECT and UDP ASSOCIATE traffic. Integration
against a real external dnstt/SSH server is still not covered.
