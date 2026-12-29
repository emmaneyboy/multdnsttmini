package core

import "testing"

func TestParseConfigAppliesTransportDefaults(t *testing.T) {
	cfg, err := parseConfig(`{"clones":[]}`)
	if err != nil {
		t.Fatalf("parseConfig: %v", err)
	}
	if cfg.Strategy != StrategyAdaptive {
		t.Fatalf("strategy = %q, want %q", cfg.Strategy, StrategyAdaptive)
	}
	if cfg.SendBufferKB != 1024 || cfg.RecvBufferKB != 4096 {
		t.Fatalf("buffers = %d/%d, want 1024/4096", cfg.SendBufferKB, cfg.RecvBufferKB)
	}
	if cfg.Cipher != "auto" {
		t.Fatalf("cipher = %q, want auto", cfg.Cipher)
	}
	if !cfg.TCPNoDelay || cfg.KCPNoDelay {
		t.Fatalf("TCPNoDelay/KCPNoDelay = %t/%t, want true/false", cfg.TCPNoDelay, cfg.KCPNoDelay)
	}
	if cfg.MaxReconnect != quarantineAfter {
		t.Fatalf("maxReconnect = %d, want %d", cfg.MaxReconnect, quarantineAfter)
	}
	if cfg.ConnectTimeoutSec != 20 {
		t.Fatalf("connectTimeoutSec = %d, want 20", cfg.ConnectTimeoutSec)
	}
	if cfg.DNSPollIntervalMs != 500 || cfg.DNSMaxPollIntervalMs != 10000 {
		t.Fatalf("poll = %d/%d, want 500/10000", cfg.DNSPollIntervalMs, cfg.DNSMaxPollIntervalMs)
	}
}

func TestParseConfigKeepsExplicitUnlimitedReconnect(t *testing.T) {
	cfg, err := parseConfig(`{"maxReconnect":0,"clones":[]}`)
	if err != nil {
		t.Fatalf("parseConfig: %v", err)
	}
	if cfg.MaxReconnect != 0 {
		t.Fatalf("maxReconnect = %d, want 0 (unlimited)", cfg.MaxReconnect)
	}
}

func TestParseConfigAcceptsUDPDoTDoHResolvers(t *testing.T) {
	for _, resolverType := range []string{"udp", "dot", "doh"} {
		raw := `{"clones":[{"id":"clone-1","resolvers":[{"type":"` + resolverType + `","address":"1.1.1.1"}]}]}`
		cfg, err := parseConfig(raw)
		if err != nil {
			t.Errorf("parseConfig rejected resolver type %q: %v", resolverType, err)
			continue
		}
		if got := cfg.Clones[0].Resolvers[0].Type; got != resolverType {
			t.Errorf("clone resolver type = %q, want %q", got, resolverType)
		}
	}
	for _, resolverType := range []string{"tcp", "doh2"} {
		raw := `{"clones":[{"id":"clone-1","resolvers":[{"type":"` + resolverType + `","address":"1.1.1.1:53"}]}]}`
		if _, err := parseConfig(raw); err == nil {
			t.Errorf("parseConfig accepted unsupported resolver type %q", resolverType)
		}
	}
}

func TestNormalizeResolverAddresses(t *testing.T) {
	tests := []struct {
		in   ResolverConfig
		typ  string
		addr string
	}{
		{ResolverConfig{Type: "UDP", Address: "8.8.8.8"}, "udp", "8.8.8.8:53"},
		{ResolverConfig{Type: "dot", Address: "1.1.1.1"}, "dot", "1.1.1.1:853"},
		{ResolverConfig{Type: "DoH", Address: "cloudflare-dns.com/dns-query"}, "doh", "https://cloudflare-dns.com/dns-query"},
	}
	for _, tt := range tests {
		resolver := normalizeResolver(tt.in)
		if resolver.Type != tt.typ || resolver.Address != tt.addr {
			t.Errorf("normalizeResolver(%+v) = %+v, want %s %s", tt.in, resolver, tt.typ, tt.addr)
		}
	}
}

func TestConfigUTLSDefaultAndFingerprint(t *testing.T) {
	cfg, err := parseConfig(`{"clones":[]}`)
	if err != nil {
		t.Fatalf("parseConfig: %v", err)
	}
	if cfg.UTLS != "default" {
		t.Fatalf("UTLS = %q, want default", cfg.UTLS)
	}
	changed := cfg
	changed.UTLS = "none"
	if cfg.transportFingerprint() == changed.transportFingerprint() {
		t.Fatal("transport fingerprint must change when TLS camouflage changes")
	}
}

func TestNormalizeStrategyIncludesAdaptive(t *testing.T) {
	if got := normalizeStrategy("adaptive"); got != StrategyAdaptive {
		t.Fatalf("normalizeStrategy(adaptive) = %q, want %q", got, StrategyAdaptive)
	}
}

func TestNormalizeSSHCipher(t *testing.T) {
	tests := map[string]string{
		"":                              "auto",
		"chacha20-poly1305":             "chacha20-poly1305",
		"chacha20-poly1305@openssh.com": "chacha20-poly1305",
		"aes128-gcm@openssh.com":        "aes128-gcm",
		"AES-256-GCM":                   "aes256-gcm",
		"aes256-ctr":                    "aes256-ctr",
		"unsupported-cipher":            "auto",
	}
	for input, want := range tests {
		if got := normalizeSSHCipher(input); got != want {
			t.Fatalf("normalizeSSHCipher(%q) = %q, want %q", input, got, want)
		}
	}
}

func TestTransportFingerprintTracksGlobalBuffers(t *testing.T) {
	base := defaultConfig()
	changed := base
	changed.SendBufferKB = base.SendBufferKB + 1
	if base.transportFingerprint() == changed.transportFingerprint() {
		t.Fatal("transport fingerprint did not change when the send buffer changed")
	}
}

func TestShareDefaultsAndFingerprint(t *testing.T) {
	cfg, err := parseConfig(`{"clones":[]}`)
	if err != nil {
		t.Fatalf("parseConfig: %v", err)
	}
	if cfg.Share.Enabled {
		t.Fatal("share must default to disabled")
	}
	if cfg.HevSocksPort == cfg.SocksPort {
		t.Fatalf("hevSocksPort %d must differ from public socksPort %d", cfg.HevSocksPort, cfg.SocksPort)
	}
	changed := cfg
	changed.Share.Enabled = true
	changed.Share.Auth = ShareAuthConfig{Mode: "userpass", Username: "u", Password: "p"}
	if cfg.shareFingerprint() == changed.shareFingerprint() {
		t.Fatal("share fingerprint did not change when share settings changed")
	}
	if !cfg.Share.HTTPEnabled {
		t.Fatal("share HTTP proxy must default to enabled")
	}
	httpOff := changed
	httpOff.Share.HTTPEnabled = false
	if changed.shareFingerprint() == httpOff.shareFingerprint() {
		t.Fatal("share fingerprint did not change when HTTP sharing changed")
	}
}

func TestShareAuthValidation(t *testing.T) {
	if _, err := parseConfig(`{"share":{"enabled":true,"bind":"0.0.0.0","socksPort":10808,"auth":{"mode":"userpass","username":"u","password":""}},"clones":[]}`); err == nil {
		t.Fatal("expected empty share password to be rejected")
	}
	cfg, err := parseConfig(`{"share":{"enabled":true,"bind":"0.0.0.0","socksPort":10808,"auth":{"mode":"userpass","username":"u","password":"p"}},"clones":[]}`)
	if err != nil {
		t.Fatalf("parseConfig: %v", err)
	}
	if cfg.Share.Auth.Mode != "userpass" || !cfg.Share.Enabled {
		t.Fatalf("unexpected share config: %+v", cfg.Share)
	}
}
