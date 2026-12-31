module github.com/emmaneyboy/multdnstt

go 1.24.0

require (
	github.com/flynn/noise v1.1.0
	github.com/xtaci/kcp-go/v5 v5.6.61
	github.com/xtaci/smux v1.5.50
	golang.org/x/crypto v0.47.0
	www.bamsoftware.com/git/dnstt.git v0.0.0-00010101000000-000000000000
)

require (
	github.com/klauspost/cpuid/v2 v2.2.6 // indirect
	github.com/klauspost/reedsolomon v1.12.0 // indirect
	github.com/pkg/errors v0.9.1 // indirect
	github.com/tjfoc/gmsm v1.4.1 // indirect
	golang.org/x/net v0.48.0 // indirect
	golang.org/x/sys v0.40.0 // indirect
	golang.org/x/time v0.14.0 // indirect
)

// Original dnstt (bamsoftware) release 20260501 is vendored under
// ./upstream/dnstt. Keeping the upstream import path means the dns, noise and
// turbotunnel packages stay byte-compatible with www.bamsoftware.com/git/dnstt.git.
replace www.bamsoftware.com/git/dnstt.git => ./upstream/dnstt
