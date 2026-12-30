# Vendored upstream dnstt

This directory contains unmodified copies of the importable packages from the
original dnstt project by David Fifield:

- Upstream: <https://www.bamsoftware.com/software/dnstt/>
- Git: <https://www.bamsoftware.com/git/dnstt.git>
- Release: **dnstt 20260501** (`dnstt-20260501.zip`)
- License: public domain / CC0 (see `COPYING`)

The module keeps its original import path, `www.bamsoftware.com/git/dnstt.git`,
and is wired into this repository with a local `replace` directive in
`go/go.mod`:

```
replace www.bamsoftware.com/git/dnstt.git => ./upstream/dnstt
```

## Why it is vendored

The original dnstt client is a `main` package (`dnstt-client/*.go`), so it
cannot be imported as a library. To use the original protocol inside the Android
process, multdnstt adapts the UDP DNS client transport into
`go/core/dnsttclient` and vendors the importable `dns`, `noise` and `turbotunnel`
packages here. The app engine intentionally does not include the upstream DoH
or DoT transports.

## Local modifications

Only one additive change has been made to this directory:

- `turbotunnel/queuepacketconn.go`: added `QueuePacketConn.Closed()` so the
  Android client can stop its UDP sender loops on reconnect instead of
  leaking goroutines.

Everything else is byte-for-byte upstream. The protocol, message formats,
padding, polling behaviour and crypto are unchanged.

The vendored `go.mod` intentionally keeps upstream's original dependency
requirements. The main `go/go.mod` uses KCP 5.6.61, smux 1.5.50 and noise 1.1.0
for the actual UDP-only app build.

## Updating

1. Download a newer official `dnstt-YYYYMMDD.zip`.
2. Replace `dns/dns.go`, `noise/noise.go`, `turbotunnel/*.go`, `go.mod`,
   `COPYING`, `README` and `CHANGELOG`.
3. Re-apply the `Closed()` addition.
4. Update the UDP transport adaptation in `go/core/dnsttclient` and preserve
   the app engine's UDP-only resolver support.
5. Let GitHub Actions run `go mod tidy`, `go test ./...` and `gomobile bind`.
