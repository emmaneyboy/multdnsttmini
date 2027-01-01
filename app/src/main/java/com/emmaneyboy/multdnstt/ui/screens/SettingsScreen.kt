package com.emmaneyboy.multdnstt.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BatteryChargingFull
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.BuildConfig
import com.emmaneyboy.multdnstt.data.model.AppSettings
import com.emmaneyboy.multdnstt.data.model.BalancerProfile
import com.emmaneyboy.multdnstt.data.model.SmartPoolMode
import com.emmaneyboy.multdnstt.data.model.SmartPoolStrategy
import com.emmaneyboy.multdnstt.data.model.SshCipher
import com.emmaneyboy.multdnstt.data.model.Strategy
import com.emmaneyboy.multdnstt.data.model.ThemeMode
import com.emmaneyboy.multdnstt.data.model.TransportPreset
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.ChoiceChips
import com.emmaneyboy.multdnstt.ui.components.CollapsibleCard
import com.emmaneyboy.multdnstt.ui.components.ConfirmDialog
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.KeyValueRow
import com.emmaneyboy.multdnstt.ui.components.LabeledField
import com.emmaneyboy.multdnstt.ui.components.LabeledSwitch
import com.emmaneyboy.multdnstt.ui.components.NumberField
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.BatteryOptimization

@Composable
fun SettingsScreen(vm: MainViewModel) {
    val p = LocalPalette.current
    val state by vm.state.collectAsStateWithLifecycle()
    val settings = state.settings
    val context = LocalContext.current

    var draft by remember(settings) { mutableStateOf(settings) }
    var showRestore by remember { mutableStateOf(false) }
    val batteryIgnored = remember { BatteryOptimization.isIgnoring(context) }
    val draftDirty = draft != settings
    val dnsDirty = draft.dns1.trim() != settings.dns1 || draft.dns2.trim() != settings.dns2
    val tunnelDirty = draft.copy(dns1 = settings.dns1, dns2 = settings.dns2) != settings
    // Shared by the Tunkt and Transport cards: both persist the same engine
    // settings, so either Apply button saves the complete transport section.
    val applyTransport: () -> Unit = {
        vm.updateSettings("Settings saved; some changes require reconnecting") { current ->
            current.copy(
                mtu = draft.mtu,
                socksPort = draft.socksPort,
                udpgwEnabled = draft.udpgwEnabled,
                udpgwPort = draft.udpgwPort,
                stickyUdp = draft.stickyUdp,
                mappedDns = draft.mappedDns,
                ipv6Enabled = draft.ipv6Enabled,
                keepAliveSeconds = draft.keepAliveSeconds,
                keepAliveTarget = draft.keepAliveTarget,
                healthCheckTimeoutSec = draft.healthCheckTimeoutSec,
                healthCheckFailuresBeforeReconnect = draft.healthCheckFailuresBeforeReconnect,
                healthCheckSuccessesToRecover = draft.healthCheckSuccessesToRecover,
                reconnectCooldownSec = draft.reconnectCooldownSec,
                preserveDegradedTunnel = draft.preserveDegradedTunnel,
                mainConnectionTimeoutSec = draft.mainConnectionTimeoutSec,
                maxConns = draft.maxConns,
                autoReconnect = draft.autoReconnect,
                sendBufferKb = draft.sendBufferKb,
                recvBufferKb = draft.recvBufferKb,
                cipher = draft.cipher,
                compression = draft.compression,
                tcpNoDelay = draft.tcpNoDelay,
                maxReconnect = draft.maxReconnect,
                connectTimeoutSec = draft.connectTimeoutSec,
                kcpNoDelay = draft.kcpNoDelay,
                dnsPollIntervalMs = draft.dnsPollIntervalMs,
                dnsMaxPollIntervalMs = draft.dnsMaxPollIntervalMs,
                smartPool = draft.smartPool.copy(
                    mode = SmartPoolMode.fromWire(draft.smartPool.mode).wire,
                    strategy = SmartPoolStrategy.fromWire(draft.smartPool.strategy).wire,
                    maxConcurrent = draft.smartPool.maxConcurrent.coerceIn(1, 32),
                    queryDuplication = draft.smartPool.queryDuplication.coerceIn(1, 3),
                    initialCapacityQps = draft.smartPool.initialCapacityQps.coerceIn(1, 100000),
                    minCapacityQps = draft.smartPool.minCapacityQps.coerceIn(1, 100000),
                    maxCapacityQps = draft.smartPool.maxCapacityQps.coerceIn(1, 100000),
                    probeIntervalSec = draft.smartPool.probeIntervalSec.coerceIn(5, 300),
                    degradedProbeIntervalSec = draft.smartPool.degradedProbeIntervalSec.coerceIn(5, 300),
                    recoveryCooldownSec = draft.smartPool.recoveryCooldownSec.coerceIn(5, 600),
                    recoverySuccesses = draft.smartPool.recoverySuccesses.coerceIn(1, 10),
                ),
            )
        }
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp),
        contentPadding = PaddingValues(top = 14.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            PageHeader(
                title = "Settings",
                subtitle = "VpnService, proxies & transport",
            )
        }

        item {
            CollapsibleCard(title = "Appearance", initiallyExpanded = true) {
                Eyebrow("Theme")
                ChoiceChips(
                    options = ThemeMode.entries.map { it.wire to it.label },
                    selected = settings.themeMode,
                    onSelect = { value -> vm.setTheme(ThemeMode.fromWire(value)) },
                )
                HelpText("System follows the Android dark/light setting.")
            }
        }

        item {
            CollapsibleCard(
                title = "DNS tunnel",
                subtitle = "DNS1/DNS2 are used for apps routed through the VPN when mapped DNS is off.",
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    LabeledField(
                        "DNS1",
                        draft.dns1,
                        { draft = draft.copy(dns1 = it) },
                        placeholder = "8.8.8.8",
                        modifier = Modifier.weight(1f),
                    )
                    LabeledField(
                        "DNS2",
                        draft.dns2,
                        { draft = draft.copy(dns2 = it) },
                        placeholder = "8.8.4.4",
                        modifier = Modifier.weight(1f),
                    )
                }
                HelpText(
                    "Mapped DNS (default) answers queries locally and lets the server resolve names, so the " +
                        "UDP gateway is not needed for name resolution. With mapped DNS off, queries go to " +
                        "DNS1/DNS2 through the tunnel and require a working UDP gateway. Reconnect after applying.",
                )
                PillButton(
                    text = "Apply DNS",
                    onClick = {
                        vm.updateSettings("DNS settings saved; reconnect to apply") { current ->
                            current.copy(dns1 = draft.dns1.trim(), dns2 = draft.dns2.trim())
                        }
                    },
                    kind = PillKind.PRIMARY,
                    enabled = dnsDirty,
                    height = 40.dp,
                )
            }
        }

        item {
            CollapsibleCard(title = "Load balancing", subtitle = "Applies live without restarting unchanged clones.") {
                Eyebrow("Strategy")
                ChoiceChips(
                    options = Strategy.entries.map { it.wire to it.label },
                    selected = settings.strategy,
                    onSelect = { value -> vm.setStrategy(Strategy.fromWire(value)) },
                )
                HelpText(Strategy.fromWire(settings.strategy).description)
                HorizontalDivider(color = p.border)
                Eyebrow("Failure sensitivity")
                ChoiceChips(
                    options = BalancerProfile.entries.map { it.wire to it.label },
                    selected = settings.balancerProfile,
                    onSelect = { value -> vm.setBalancerProfile(BalancerProfile.fromWire(value)) },
                )
                HelpText(
                    BalancerProfile.fromWire(settings.balancerProfile).description +
                        ". Used by Adaptive and Power of two.",
                )
                HorizontalDivider(color = p.border)
                LabeledSwitch(
                    title = "Capacity-aware scoring (experimental)",
                    subtitle = "Adaptive and Power of two prefer clones with the highest observed speed and spare " +
                        "headroom, and avoid a clone saturated by a big transfer. Applies live; turn off if it " +
                        "behaves worse for you.",
                    checked = settings.capacityAwareBalancing,
                    onCheckedChange = { vm.setCapacityAwareBalancing(it) },
                )
                HorizontalDivider(color = p.border)
                SettingsActions(
                    applyEnabled = tunnelDirty,
                    onApply = applyTransport,
                    discardEnabled = draftDirty,
                    onDiscard = {
                        draft = settings
                        vm.notifyActionCompleted("Unsaved settings discarded")
                    },
                )
            }
        }

        item {
            CollapsibleCard(
                title = "Smart Resolver Pool",
                subtitle = "Smart Pool Only: every DNS query is planned by the pool. It cannot be disabled or bypassed.",
                initiallyExpanded = true,
            ) {
                HelpText(
                    "Smart Pool is always on in this build. Legacy preferred-resolver, sequential fallback and " +
                        "quick probe-on-connect paths have been removed; DoT/DoH remain future work (UDP only).",
                )
                Eyebrow("Pool mode")
                ChoiceChips(
                    options = SmartPoolMode.entries.map { it.wire to it.label },
                    selected = SmartPoolMode.fromWire(draft.smartPool.mode).wire,
                    onSelect = { value ->
                        draft = draft.copy(
                            smartPool = draft.smartPool.copy(mode = SmartPoolMode.fromWire(value).wire),
                        )
                    },
                )
                HelpText(SmartPoolMode.fromWire(draft.smartPool.mode).description)
                Eyebrow("Selection strategy")
                ChoiceChips(
                    options = SmartPoolStrategy.entries.map { it.wire to it.label },
                    selected = SmartPoolStrategy.fromWire(draft.smartPool.strategy).wire,
                    onSelect = { value ->
                        draft = draft.copy(
                            smartPool = draft.smartPool.copy(strategy = SmartPoolStrategy.fromWire(value).wire),
                        )
                    },
                )
                HelpText(SmartPoolStrategy.fromWire(draft.smartPool.strategy).description)
                HorizontalDivider(color = p.border)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField(
                        "Max concurrent queries / resolver",
                        draft.smartPool.maxConcurrent,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(maxConcurrent = it.coerceIn(1, 32)),
                            )
                        },
                        Modifier.weight(1f),
                        supportingText = "Per-resolver in-flight cap (1–32)",
                    )
                    NumberField(
                        "Query duplication",
                        draft.smartPool.queryDuplication,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(queryDuplication = it.coerceIn(1, 3)),
                            )
                        },
                        Modifier.weight(1f),
                        supportingText = "Resolvers per query (1–3)",
                    )
                }
                HelpText(
                    "Starts with one resolver. Above 1, the pool sends a distinct backup only when the first " +
                        "reply is slow or rate-limited; the delay adapts to measured latency. Higher limits can " +
                        "use more data and battery when resolvers are slow. In shared mode, concurrent slots " +
                        "are weighted by clone weight, and idle shares can be borrowed.",
                )
                HorizontalDivider(color = p.border)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField(
                        "Initial capacity (QPS)",
                        draft.smartPool.initialCapacityQps,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(initialCapacityQps = it.coerceIn(1, 100000)),
                            )
                        },
                        Modifier.weight(1f),
                    )
                    NumberField(
                        "Min capacity (QPS)",
                        draft.smartPool.minCapacityQps,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(minCapacityQps = it.coerceIn(1, 100000)),
                            )
                        },
                        Modifier.weight(1f),
                    )
                    NumberField(
                        "Max capacity (QPS)",
                        draft.smartPool.maxCapacityQps,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(maxCapacityQps = it.coerceIn(1, 100000)),
                            )
                        },
                        Modifier.weight(1f),
                    )
                }
                HorizontalDivider(color = p.border)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField(
                        "Probe interval healthy (s)",
                        draft.smartPool.probeIntervalSec,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(probeIntervalSec = it.coerceIn(5, 300)),
                            )
                        },
                        Modifier.weight(1f),
                    )
                    NumberField(
                        "Probe interval degraded (s)",
                        draft.smartPool.degradedProbeIntervalSec,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(degradedProbeIntervalSec = it.coerceIn(5, 300)),
                            )
                        },
                        Modifier.weight(1f),
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField(
                        "Recovery cooldown (s)",
                        draft.smartPool.recoveryCooldownSec,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(recoveryCooldownSec = it.coerceIn(5, 600)),
                            )
                        },
                        Modifier.weight(1f),
                    )
                    NumberField(
                        "Recovery successes",
                        draft.smartPool.recoverySuccesses,
                        {
                            draft = draft.copy(
                                smartPool = draft.smartPool.copy(recoverySuccesses = it.coerceIn(1, 10)),
                            )
                        },
                        Modifier.weight(1f),
                    )
                }
                HelpText(
                    "Capacity learning is AIMD: rate limits/REFUSED/SERVFAIL and repeated timeouts reduce capacity " +
                        "toward Min; healthy traffic grows it toward Max. Backed-off resolvers are excluded from " +
                        "normal selection until recovery probes succeed, while an entirely cooling-down pool still " +
                        "serves from the least-bad resolver. All resolver sockets stay protected by the VPN service.",
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    PillButton(
                        text = "Apply",
                        onClick = applyTransport,
                        kind = PillKind.PRIMARY,
                        enabled = tunnelDirty,
                        modifier = Modifier.weight(1f),
                        height = 40.dp,
                    )
                    PillButton(
                        text = "Discard",
                        onClick = {
                            draft = settings
                            vm.notifyActionCompleted("Unsaved settings discarded")
                        },
                        kind = PillKind.SECONDARY,
                        enabled = draftDirty,
                        modifier = Modifier.weight(1f),
                        height = 40.dp,
                    )
                }
            }
        }

        item {
            CollapsibleCard(title = "Tunnel", subtitle = "Changes are reconciled on Apply.") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField("MTU", draft.mtu, { draft = draft.copy(mtu = it) }, Modifier.weight(1f))
                    NumberField("SOCKS port", draft.socksPort, { draft = draft.copy(socksPort = it) }, Modifier.weight(1f))
                }
                LabeledField(
                    "Health probe interval (seconds)",
                    draft.keepAliveSeconds.toString(),
                    { text ->
                        draft = draft.copy(
                            keepAliveSeconds = text.filter { it.isDigit() }.take(4).toIntOrNull() ?: 10,
                        )
                    },
                    supportingText = "Each clone opens a direct-tcpip probe to the target at this interval. Minimum 10 seconds; " +
                        "timeouts alone do not mark the transport dead while proxied traffic is recent.",
                )
                LabeledField(
                    "Keep-alive / forward target",
                    draft.keepAliveTarget,
                    { draft = draft.copy(keepAliveTarget = it) },
                    placeholder = "1.1.1.1:443",
                    supportingText = "Host:port opened through the tunnel to confirm a clone still forwards traffic.",
                )
                HorizontalDivider(color = p.border)
                LabeledSwitch(
                    title = "UDP gateway (udpgw)",
                    subtitle = "Relay UDP through SSH to 127.0.0.1:7300; applied with Apply. UDP errors do not restart clones.",
                    checked = draft.udpgwEnabled,
                    onCheckedChange = { draft = draft.copy(udpgwEnabled = it) },
                )
                NumberField("Local udpgw bridge port", draft.udpgwPort, { draft = draft.copy(udpgwPort = it) })
                LabeledSwitch(
                    title = "Sticky UDP session",
                    subtitle = "Pin UDP to one clone and fail over automatically",
                    checked = draft.stickyUdp,
                    onCheckedChange = { draft = draft.copy(stickyUdp = it) },
                )
                HorizontalDivider(color = p.border)
                LabeledSwitch(
                    title = "Mapped DNS (recommended)",
                    subtitle = "Answer DNS inside hev-socks5-tunnel and let the server resolve names. " +
                        "Removes the UDP gateway from the DNS path and never returns AAAA records. " +
                        "DNS1/DNS2 are ignored while enabled.",
                    checked = draft.mappedDns,
                    onCheckedChange = { draft = draft.copy(mappedDns = it) },
                )
                LabeledSwitch(
                    title = "Route IPv6 in the VPN",
                    subtitle = "Only enable when the dnstt/SSH server has working IPv6. Advertising ::/0 " +
                        "with an IPv4-only server breaks dual-stack sites (Google Play, YouTube).",
                    checked = draft.ipv6Enabled,
                    onCheckedChange = { draft = draft.copy(ipv6Enabled = it) },
                )
                HorizontalDivider(color = p.border)
                NumberField("Max concurrent connections", draft.maxConns, { draft = draft.copy(maxConns = it) })
                Eyebrow("Log level")
                ChoiceChips(
                    options = listOf("debug" to "Debug", "info" to "Info", "warn" to "Warn", "error" to "Error"),
                    selected = settings.logLevel,
                    onSelect = { value ->
                        vm.updateSettings("Log level updated") { it.copy(logLevel = value) }
                    },
                )
                SettingsActions(
                    applyEnabled = tunnelDirty,
                    onApply = applyTransport,
                    discardEnabled = draftDirty,
                    onDiscard = {
                        draft = settings
                        vm.notifyActionCompleted("Unsaved settings discarded")
                    },
                )
                HelpText(
                    "MTU, SOCKS port, TLS camouflage and probe interval changes apply on the next connection; " +
                        "clone and strategy edits reconcile live.",
                    faint = true,
                )
            }
        }

        item {
            CollapsibleCard(
                title = "Advanced connection stability",
                subtitle = "Diagnostic health checks; recent proxied traffic always counts as liveness. Applied live on Apply.",
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField(
                        "Health-check timeout (s)",
                        draft.healthCheckTimeoutSec,
                        { draft = draft.copy(healthCheckTimeoutSec = it) },
                        Modifier.weight(1f),
                    )
                    NumberField(
                        "Failures before reconnect",
                        draft.healthCheckFailuresBeforeReconnect,
                        { draft = draft.copy(healthCheckFailuresBeforeReconnect = it) },
                        Modifier.weight(1f),
                    )
                }
                HelpText(
                    "A probe timeout is diagnostic evidence, not automatically a DNS/SSH transport failure. " +
                        "Timeout bounds each keep-alive probe (3–120 s, default 15). A clone is marked degraded " +
                        "after consecutive failed checks and only asks to reconnect at the failure threshold " +
                        "(2–20, default 5); recent successful proxied traffic suppresses both.",
                )
                LabeledSwitch(
                    title = "Preserve degraded transport (recommended)",
                    subtitle = "Keep a degraded clone's active DNS/SSH transport instead of recycling it at the failure " +
                        "threshold. A terminated SSH session still reconnects, and the clone recovers after consecutive " +
                        "successful checks. Turn off to let repeated failures recycle the clone.",
                    checked = draft.preserveDegradedTunnel,
                    onCheckedChange = { draft = draft.copy(preserveDegradedTunnel = it) },
                )
                HelpText(
                    "Keep-alive interval and target are configured in the Tunnel card above. Health-check policies " +
                        "apply live without restarting active clones or the VPN service.",
                    faint = true,
                )
                SettingsActions(
                    applyEnabled = tunnelDirty,
                    onApply = applyTransport,
                    discardEnabled = draftDirty,
                    onDiscard = {
                        draft = settings
                        vm.notifyActionCompleted("Unsaved settings discarded")
                    },
                )
            }
        }

        item {
            CollapsibleCard(
                title = "Transport & performance",
                subtitle = "Slow-DNS tuning and presets. Applied when clones reconnect; most transport changes recycle them on Apply.",
            ) {
                val detectedPreset = TransportPreset.detect(draft)
                Eyebrow("Preset")
                ChoiceChips(
                    options = TransportPreset.entries.map { it.wire to it.label },
                    selected = detectedPreset?.wire ?: "custom",
                    onSelect = { value ->
                        TransportPreset.fromWire(value)?.let { preset ->
                            draft = preset.applyTo(draft)
                        }
                    },
                )
                HelpText(
                    detectedPreset?.description
                        ?: "Custom values — pick a preset or keep tuning the advanced knobs below.",
                )
                HorizontalDivider(color = p.border)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField(
                        "Send buffer (KiB)",
                        draft.sendBufferKb,
                        { draft = draft.copy(sendBufferKb = it) },
                        Modifier.weight(1f),
                    )
                    NumberField(
                        "Receive buffer (KiB)",
                        draft.recvBufferKb,
                        { draft = draft.copy(recvBufferKb = it) },
                        Modifier.weight(1f),
                    )
                }
                HelpText(
                    "Send/receive buffers size the smux stream window, KCP window and outbound socket buffers. " +
                        "1024/4096 KiB preserves the previous engine defaults; lower them on constrained devices " +
                        "or raise them on high-RTT links.",
                )
                Eyebrow("SSH cipher")
                ChoiceChips(
                    options = SshCipher.entries.map { it.wire to it.label },
                    selected = SshCipher.fromWire(draft.cipher).wire,
                    onSelect = { draft = draft.copy(cipher = it) },
                )
                HelpText(
                    "Selects the SSH transport cipher (the dnstt Noise layer itself is fixed to ChaCha20-Poly1305). " +
                        "The choice is preferred first and the remaining supported ciphers act as fallbacks, so an " +
                        "unsupported choice cannot break the handshake. ChaCha20-Poly1305 is usually fastest on mobile " +
                        "CPUs without AES acceleration.",
                )
                HorizontalDivider(color = p.border)
                LabeledSwitch(
                    title = "TCP_NODELAY",
                    subtitle = "Disable Nagle on TCP sockets and forwarded streams for lower interactive latency.",
                    checked = draft.tcpNoDelay,
                    onCheckedChange = { draft = draft.copy(tcpNoDelay = it) },
                )
                LabeledSwitch(
                    title = "KCP low-latency mode",
                    subtitle = "Fast retransmit (nodelay=1, 10 ms interval, resend=2). Better loss recovery on slow DNS links; slightly more overhead.",
                    checked = draft.kcpNoDelay,
                    onCheckedChange = { draft = draft.copy(kcpNoDelay = it) },
                )
                LabeledSwitch(
                    title = "Stream compression (experimental)",
                    subtitle = "Requests DEFLATE on the SSH stream. Standard dnstt/sshd negotiates 'none', so the engine logs this as unsupported and continues uncompressed.",
                    checked = draft.compression,
                    onCheckedChange = { draft = draft.copy(compression = it) },
                )
                HorizontalDivider(color = p.border)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField(
                        "Connect timeout (s)",
                        draft.connectTimeoutSec,
                        { draft = draft.copy(connectTimeoutSec = it) },
                        Modifier.weight(1f),
                    )
                    NumberField(
                        "Max reconnects",
                        draft.maxReconnect,
                        { draft = draft.copy(maxReconnect = it) },
                        Modifier.weight(1f),
                    )
                }
                HelpText(
                    "Connect timeout bounds DNS/SSH setup and the matching hev tunnel budget. Max reconnects is the " +
                        "number of consecutive failed attempts before a 30 s quarantine; 0 retries forever.",
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    NumberField(
                        "DNS poll start (ms)",
                        draft.dnsPollIntervalMs,
                        { draft = draft.copy(dnsPollIntervalMs = it) },
                        Modifier.weight(1f),
                    )
                    NumberField(
                        "DNS poll max (ms)",
                        draft.dnsMaxPollIntervalMs,
                        { draft = draft.copy(dnsMaxPollIntervalMs = it) },
                        Modifier.weight(1f),
                    )
                }
                HelpText(
                    "Polling keeps a downstream DNS query in flight while the tunnel is idle. A short start interval " +
                        "improves responsiveness; the maximum caps background polling.",
                )
                SettingsActions(
                    applyEnabled = tunnelDirty,
                    onApply = applyTransport,
                    discardEnabled = draftDirty,
                    onDiscard = { draft = settings },
                )
                HelpText(
                    "Presets map to the existing buffers, KCP mode, timeout and DNS poll knobs. Applying any transport change goes through the normal fingerprint reconcile and recycles clones.",
                    faint = true,
                )
            }
        }

        item {
            CollapsibleCard(title = "Battery & resilience") {
                LabeledSwitch(
                    title = "Automatic reconnect",
                    subtitle = "Reconnect degraded clones after network transitions",
                    checked = draft.autoReconnect,
                    onCheckedChange = { draft = draft.copy(autoReconnect = it) },
                )
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        Icons.Filled.BatteryChargingFull,
                        contentDescription = null,
                        tint = if (batteryIgnored) p.green else p.amber,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        if (batteryIgnored) "Exempt from battery optimisation" else "Battery optimisation is enabled",
                        color = if (batteryIgnored) p.green else p.text,
                        fontSize = 11.5.sp,
                        fontWeight = if (batteryIgnored) androidx.compose.ui.text.font.FontWeight.SemiBold else null,
                        modifier = Modifier.weight(1f),
                    )
                }
                val oem = remember { BatteryOptimization.oemIntent(context) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    PillButton(
                        text = "Request exemption",
                        onClick = {
                            runCatching { context.startActivity(BatteryOptimization.requestIgnoreIntent(context)) }
                                .onFailure { runCatching { context.startActivity(BatteryOptimization.settingsIntent()) } }
                        },
                        kind = PillKind.PRIMARY,
                        modifier = Modifier.weight(1f),
                        compact = true,
                        height = 38.dp,
                    )
                    if (oem != null) {
                        PillButton(
                            text = "OEM settings",
                            onClick = { runCatching { context.startActivity(oem) } },
                            kind = PillKind.SECONDARY,
                            modifier = Modifier.weight(1f),
                            compact = true,
                            height = 38.dp,
                        )
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    BatteryOptimization.tips.forEach { tip ->
                        Text(
                            "• $tip",
                            color = p.muted,
                            fontSize = 10.5.sp,
                            lineHeight = 15.sp,
                        )
                    }
                }
            }
        }

        item {
            CollapsibleCard(title = "Maintenance") {
                PillButton(
                    text = "Restore default settings",
                    onClick = { showRestore = true },
                    kind = PillKind.DANGER,
                    icon = Icons.Filled.Refresh,
                    modifier = Modifier.fillMaxWidth(),
                    height = 42.dp,
                )
                HelpText(
                    "Resets theme, MTU, ports, strategy, keep-alive, transport tuning, split selection and log level. " +
                        "Profiles, resolvers and clones are kept.",
                )
            }
        }

        item {
            CollapsibleCard(title = "About") {
                KeyValueRow("App version", "${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})")
                KeyValueRow("Go core", BuildConfig.GO_CORE_VERSION)
                KeyValueRow("Package", BuildConfig.APPLICATION_ID)
                KeyValueRow("Engine", "dnstt · SSH · SOCKS5 · udpgw · hev-socks5-tunnel")
                HelpText("Traffic counters reset without dropping the VPN. Clone edits are reconciled by diff.")
            }
        }
    }

    if (showRestore) {
        ConfirmDialog(
            title = "Restore default settings?",
            text = "All preferences return to defaults. Profiles, resolvers and clones are preserved.",
            confirmLabel = "Restore",
            onConfirm = {
                vm.restoreDefaults()
                draft = AppSettings()
            },
            onDismiss = { showRestore = false },
        )
    }
}

@Composable
private fun HelpText(text: String, faint: Boolean = false) {
    val p = LocalPalette.current
    Text(
        text,
        color = if (faint) p.faint else p.muted,
        fontSize = if (faint) 10.5.sp else 11.5.sp,
        lineHeight = if (faint) 15.sp else 16.sp,
    )
}

@Composable
private fun SettingsActions(
    applyEnabled: Boolean,
    onApply: () -> Unit,
    discardEnabled: Boolean,
    onDiscard: () -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        PillButton(
            text = "Apply",
            onClick = onApply,
            kind = PillKind.PRIMARY,
            enabled = applyEnabled,
            modifier = Modifier.weight(1f),
            height = 40.dp,
        )
        PillButton(
            text = "Discard",
            onClick = onDiscard,
            kind = PillKind.SECONDARY,
            enabled = discardEnabled,
            modifier = Modifier.weight(1f),
            height = 40.dp,
        )
    }
}
