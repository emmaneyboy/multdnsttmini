package com.emmaneyboy.multdnstt.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.NetworkCheck
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Speed
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.data.model.BalancerProfile
import com.emmaneyboy.multdnstt.data.model.SmartPoolMode
import com.emmaneyboy.multdnstt.data.model.SmartPoolStrategy
import com.emmaneyboy.multdnstt.data.model.Strategy
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.AppCard
import com.emmaneyboy.multdnstt.ui.components.Chip
import com.emmaneyboy.multdnstt.ui.components.ChipRow
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.KeyValueRow
import com.emmaneyboy.multdnstt.ui.components.LabeledField
import com.emmaneyboy.multdnstt.ui.components.LoadingState
import com.emmaneyboy.multdnstt.ui.components.Note
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.components.ProgressBar
import com.emmaneyboy.multdnstt.ui.components.StatTile
import com.emmaneyboy.multdnstt.ui.components.StateChip
import com.emmaneyboy.multdnstt.ui.components.stateColor
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.formatCount
import com.emmaneyboy.multdnstt.util.formatRtt
import java.util.Locale

@Composable
fun DiagnosticsScreen(vm: MainViewModel) {
    val p = LocalPalette.current
    val state by vm.state.collectAsStateWithLifecycle()
    val report by vm.pingReport.collectAsStateWithLifecycle()
    val pinging by vm.pinging.collectAsStateWithLifecycle()
    val telemetry by vm.telemetry.collectAsStateWithLifecycle()

    var target by remember { mutableStateOf(state.settings.keepAliveTarget) }
    var tab by rememberSaveable { mutableStateOf("bal") }
    val snapshot = telemetry.engine
    val pool = snapshot.smartPool
    val balancer = snapshot.balancer
    val pingReport = report
    val runDiag: () -> Unit = {
        tab = "ping"
        vm.runPing(target)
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
                title = "Monitor",
                subtitle = "Live diagnostics & reachability",
                trailing = {
                    PillButton(
                        text = if (pinging) "Probing…" else "Run diag",
                        onClick = runDiag,
                        kind = PillKind.PRIMARY,
                        icon = Icons.Filled.NetworkCheck,
                        enabled = !pinging,
                        compact = true,
                        height = 34.dp,
                    )
                },
            )
        }

        item {
            AppCard {
                Eyebrow("Reachability test")
                Text(
                    "Measures RTT per clone and per resolver without restarting anything.",
                    color = p.muted,
                    fontSize = 11.5.sp,
                    lineHeight = 16.sp,
                )
                LabeledField(
                    "Keep-alive / probe target",
                    target,
                    { target = it },
                    placeholder = "1.1.1.1:443",
                    supportingText = "SSH direct-tcpip channel is opened to this host:port through each clone",
                )
                PillButton(
                    text = if (pinging) "Probing…" else "Run diagnostics",
                    onClick = runDiag,
                    kind = PillKind.PRIMARY,
                    icon = Icons.Filled.NetworkCheck,
                    enabled = !pinging,
                    modifier = Modifier.fillMaxWidth(),
                    height = 42.dp,
                )
            }
        }

        item {
            ChipRow(
                items = listOf(
                    "bal" to "Balancer",
                    "pool" to "Pool",
                    "clones" to "Clones",
                    "udp" to "UDP GW",
                    "ping" to "Ping",
                ),
                selected = tab,
                onSelect = { tab = it },
            )
        }

        when (tab) {
            "bal" -> {
                item {
                    AppCard {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Eyebrow("Load balancer", modifier = Modifier.weight(1f))
                            StateChip(balancer.strategy.ifBlank { snapshot.strategy }.ifBlank { "idle" })
                        }
                        Text(
                            "Why the last connection went where it did.",
                            color = p.muted,
                            fontSize = 11.5.sp,
                        )
                        KeyValueRow(
                            "Strategy",
                            Strategy.fromWire(balancer.strategy.ifBlank { snapshot.strategy }).label,
                        )
                        KeyValueRow(
                            "Failure sensitivity",
                            BalancerProfile.fromWire(balancer.profile).label,
                        )
                        KeyValueRow(
                            "Candidates",
                            "${balancer.candidates} (${balancer.healthy} healthy, ${balancer.degraded} degraded)",
                        )
                        KeyValueRow("Last pick", balancer.picked.ifBlank { "none yet" })
                        if (balancer.reason.isNotBlank()) {
                            Note(balancer.reason)
                        }
                        if (balancer.skipped.isNotEmpty()) {
                            HorizontalDivider(color = p.border)
                            Eyebrow("Skipped clones")
                            balancer.skipped.forEach { skip ->
                                KeyValueRow(skip.name, skip.reason, valueColor = p.amber)
                            }
                        }
                    }
                }
            }

            "pool" -> {
                item {
                    AppCard {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Eyebrow("Smart Resolver Pool", modifier = Modifier.weight(1f))
                            StateChip(pool.backend.ifBlank { "idle" })
                        }
                        Text(
                            "Smart Pool Only: the single path for all DNS query distribution.",
                            color = p.muted,
                            fontSize = 11.5.sp,
                            lineHeight = 16.sp,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            StatTile("Active", "${pool.active}/${pool.total}", Modifier.weight(1f))
                            StatTile("Healthy", pool.healthy.toString(), Modifier.weight(1f), accent = p.green)
                            StatTile(
                                "Degraded",
                                pool.degraded.toString(),
                                Modifier.weight(1f),
                                accent = if (pool.degraded > 0) p.amber else p.text,
                            )
                            StatTile(
                                "Backoff",
                                pool.backoff.toString(),
                                Modifier.weight(1f),
                                accent = if (pool.backoff > 0) p.red else p.text,
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            StatTile("Queries", formatCount(pool.queries), Modifier.weight(1f))
                            StatTile("Max hedge", "×${pool.queryDuplication}", Modifier.weight(1f))
                            StatTile(
                                "Limited",
                                formatCount(pool.rateLimited),
                                Modifier.weight(1f),
                                accent = if (pool.rateLimited > 0) p.amber else p.text,
                            )
                            StatTile(
                                "Timeouts",
                                formatCount(pool.timeouts),
                                Modifier.weight(1f),
                                accent = if (pool.timeouts > 0) p.red else p.text,
                            )
                        }
                        HorizontalDivider(color = p.border)
                        KeyValueRow("Mode", SmartPoolMode.fromWire(pool.mode).label)
                        KeyValueRow("Strategy", SmartPoolStrategy.fromWire(pool.strategy).label)
                        if (SmartPoolMode.fromWire(pool.mode) == SmartPoolMode.SHARED) {
                            Note(
                                "Source: ${pool.sharedSource.ifBlank { "unknown" }} · " +
                                    "${pool.sharedCandidates} candidates · ${pool.eligible} eligible · " +
                                    "${pool.inflight}/${pool.poolMaxConcurrent} in flight",
                            )
                        }
                        KeyValueRow("State", pool.backend.ifBlank { "idle" })
                        KeyValueRow("In flight", "${pool.inflight}/${pool.poolMaxConcurrent}")
                        KeyValueRow(
                            "Best resolver",
                            if (pool.bestResolver.isBlank()) "—" else
                                "${pool.bestResolver} (${String.format(Locale.US, "%.1f", pool.bestScore)})",
                        )
                        KeyValueRow(
                            "Worst resolver",
                            if (pool.worstResolver.isBlank()) "—" else
                                "${pool.worstResolver} (${String.format(Locale.US, "%.1f", pool.worstScore)})",
                        )
                        KeyValueRow(
                            "Queries",
                            "${formatCount(pool.queries)} total · ${formatCount(pool.duplicated)} duplicated",
                        )
                        KeyValueRow(
                            "Pressure",
                            "${formatCount(pool.rateLimited)} rate-limited · ${formatCount(pool.timeouts)} timeouts",
                        )
                        KeyValueRow(
                            "Policy",
                            "hedge up to ×${pool.queryDuplication} · max ${pool.maxConcurrent} in-flight/resolver · " +
                                "probe ${pool.probeIntervalSec}s/${pool.degradedProbeIntervalSec}s degraded · " +
                                "recovery ${pool.recoveryCooldownSec}s",
                        )
                        if (pool.lastDecision.isNotBlank()) {
                            KeyValueRow("Last decision", pool.lastDecision)
                        }
                        if (pool.backend == "backing_off") {
                            Note(
                                "All resolvers are cooling down; the pool still serves from the least-bad " +
                                    "one while background probes test recovery.",
                                warn = true,
                            )
                        }
                    }
                }

                if (snapshot.resolvers.isNotEmpty()) {
                    item {
                        Eyebrow("Resolver pool table (live)", modifier = Modifier.padding(top = 4.dp, start = 2.dp))
                    }
                    items(snapshot.resolvers, key = { it.id + it.address }) { resolver ->
                        val nowMs = System.currentTimeMillis()
                        val backoffRemainingMs = if (resolver.backoffUntilMs > nowMs) {
                            resolver.backoffUntilMs - nowMs
                        } else {
                            0L
                        }
                        val backoffText = if (backoffRemainingMs > 0) {
                            "${(backoffRemainingMs + 999) / 1000}s remaining"
                        } else {
                            "none"
                        }
                        val errorText = resolver.lastError.ifBlank {
                            resolver.cooldownReason.ifBlank { "none" }
                        }
                        AppCard(padding = 12.dp) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                StateChip(resolver.poolState.ifBlank { "unknown" })
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        resolver.name.ifBlank { resolver.address },
                                        color = p.text,
                                        fontSize = 13.5.sp,
                                        fontWeight = FontWeight.Bold,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        "${resolver.type.uppercase()} · ${resolver.address}" +
                                            if (resolver.global) " · global" else " · per-clone",
                                        color = p.muted,
                                        fontSize = 10.5.sp,
                                        fontFamily = FontFamily.Monospace,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                Text(
                                    "score " + String.format(Locale.US, "%.1f", resolver.poolScore),
                                    color = p.text,
                                    fontSize = 11.5.sp,
                                    fontWeight = FontWeight.Bold,
                                )
                            }
                            ProgressBar(
                                fraction = (resolver.poolScore / 100.0).toFloat(),
                                modifier = Modifier.fillMaxWidth(),
                                color = stateColor(resolver.poolState),
                                height = 5.dp,
                            )
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                StatTile(
                                    "Capacity",
                                    String.format(Locale.US, "%.1f", resolver.capacityQps) + " qps",
                                    Modifier.weight(1f),
                                )
                                StatTile(
                                    "Recent",
                                    String.format(Locale.US, "%.2f", resolver.recentQps) + " qps",
                                    Modifier.weight(1f),
                                )
                                StatTile("In-flight", resolver.inflight.toString(), Modifier.weight(1f))
                                StatTile("RTT", formatRtt(resolver.rttMs), Modifier.weight(1f))
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                StatTile("Queries", formatCount(resolver.poolQueries), Modifier.weight(1f))
                                StatTile("OK", formatCount(resolver.poolSuccesses), Modifier.weight(1f))
                                StatTile("Fail", formatCount(resolver.poolFailures), Modifier.weight(1f))
                                StatTile(
                                    "Success",
                                    String.format(
                                        Locale.US,
                                        "%.0f%%",
                                        (if (resolver.poolSuccessRate > 0.0) {
                                            resolver.poolSuccessRate
                                        } else {
                                            resolver.successRate
                                        }) * 100.0,
                                    ),
                                    Modifier.weight(1f),
                                )
                            }
                            Text(
                                "rate-limited ${formatCount(resolver.rateLimited)} · " +
                                    "pool timeouts ${formatCount(resolver.poolTimeouts)}",
                                color = p.muted,
                                fontSize = 10.5.sp,
                            )
                            Text(
                                "backoff $backoffText · last error $errorText",
                                color = if (resolver.lastError.isNotBlank() || resolver.cooldownReason.isNotBlank()) {
                                    p.red
                                } else {
                                    p.muted
                                },
                                fontSize = 10.5.sp,
                                lineHeight = 14.sp,
                            )
                        }
                    }
                }
            }

            "clones" -> {
                if (pingReport != null && pingReport.clones.isNotEmpty()) {
                    items(pingReport.clones, key = { it.id }) { result ->
                        val clone = snapshot.clones.firstOrNull { it.id == result.id }
                        AppCard(padding = 12.dp) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                StateChip(result.state.ifBlank { if (result.ok) "healthy" else "quarantined" })
                                Text(
                                    result.name,
                                    color = p.text,
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.Bold,
                                    modifier = Modifier.weight(1f),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    if (result.ok) formatRtt(result.rttMs) else "failed",
                                    color = if (result.ok) p.green else p.red,
                                    fontSize = 11.5.sp,
                                    fontWeight = FontWeight.Bold,
                                )
                            }
                            if (!result.ok && result.error.isNotBlank()) {
                                Note(result.error, warn = true)
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                StatTile("Resolver", result.resolver.ifBlank { "—" }, Modifier.weight(1.4f))
                                StatTile("Score", result.score.toString(), Modifier.weight(1f))
                                StatTile("Fail streak", result.failureStreak.toString(), Modifier.weight(1f))
                                StatTile("Soft fails", result.softFailures.toString(), Modifier.weight(1f))
                            }
                            if (clone != null) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    StateChip(clone.udpgwHealth)
                                    Text(
                                        "UDPGW capability",
                                        color = p.muted,
                                        fontSize = 11.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                }
                                if (clone.udpgwLastError.isNotBlank()) {
                                    Note(clone.udpgwLastError, warn = true)
                                }
                            }
                            if (result.lastError.isNotBlank() && result.lastError != result.error) {
                                Note(result.lastError, warn = true)
                            }
                            if (result.state != "healthy") {
                                PillButton(
                                    text = "Recover / re-probe clone",
                                    onClick = { vm.recoverClone(result.id) },
                                    kind = PillKind.SECONDARY,
                                    icon = Icons.Filled.Refresh,
                                    compact = true,
                                    height = 34.dp,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }
                        }
                    }
                } else {
                    item {
                        Note(
                            if (pinging) {
                                "Probing the target through each available clone…"
                            } else {
                                "Run diagnostics to record per-clone reachability. Live clone telemetry is shown below."
                            },
                        )
                    }
                    if (snapshot.clones.isEmpty()) {
                        item {
                            AppCard {
                                Text(
                                    "No clones are running yet.",
                                    color = p.muted,
                                    fontSize = 11.5.sp,
                                )
                            }
                        }
                    } else {
                        items(snapshot.clones, key = { it.id }) { clone ->
                            AppCard(padding = 12.dp) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    StateChip(clone.state)
                                    Text(
                                        clone.name,
                                        color = p.text,
                                        fontSize = 13.5.sp,
                                        fontWeight = FontWeight.Bold,
                                        modifier = Modifier.weight(1f),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        formatRtt(clone.latencyMs),
                                        color = p.text,
                                        fontSize = 11.5.sp,
                                        fontWeight = FontWeight.Bold,
                                    )
                                }
                                Text(
                                    "resolver ${clone.resolver.ifBlank { "—" }} · score ${clone.score} · " +
                                        "conns ${clone.activeConns}/${clone.totalConns} · " +
                                        "fail streak ${clone.failureStreak} · soft ${clone.softFailures}",
                                    color = p.muted,
                                    fontSize = 10.5.sp,
                                    lineHeight = 14.sp,
                                )
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    StateChip(clone.udpgwHealth)
                                    Text(
                                        "UDPGW capability",
                                        color = p.muted,
                                        fontSize = 11.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                }
                                if (clone.lastError.isNotBlank()) {
                                    Note(clone.lastError, warn = true)
                                }
                            }
                        }
                    }
                }
            }

            "udp" -> {
                item {
                    AppCard {
                        val udpgw = snapshot.udpgw
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Eyebrow("UDP gateway", modifier = Modifier.weight(1f))
                            StateChip(udpgw.health.ifBlank { if (udpgw.enabled) "unavailable" else "disabled" })
                        }
                        KeyValueRow("Enabled", if (udpgw.enabled) "yes" else "no")
                        KeyValueRow("Pinned clone", udpgw.pinnedCloneName.ifBlank { "not pinned yet" })
                        KeyValueRow("Pinned healthy", if (udpgw.pinnedHealthy) "yes" else "no")
                        KeyValueRow("Datagrams", formatCount(udpgw.datagrams))
                        KeyValueRow("Failovers", formatCount(udpgw.failovers))
                        KeyValueRow("Verified clones", udpgw.verifiedClones.toString())
                        KeyValueRow("Awaiting real UDP reply", udpgw.candidateClones.toString())
                        KeyValueRow("Active sessions", udpgw.activeSessions.toString())
                        KeyValueRow("Mapped-DNS metadata misses", formatCount(snapshot.mappedDnsMetadataMisses))
                        KeyValueRow("Local bridge", udpgw.localAddr.ifBlank { "127.0.0.1:7300" })
                        if (snapshot.mappedDnsLastError.isNotBlank()) {
                            Note(snapshot.mappedDnsLastError, warn = true)
                        }
                        if (udpgw.lastError.isNotBlank()) {
                            Note(udpgw.lastError, warn = true)
                        }
                        if (udpgw.clones.isNotEmpty()) {
                            HorizontalDivider(color = p.border)
                            Eyebrow("Per-clone UDP capability")
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(max = 216.dp)
                                    .verticalScroll(rememberScrollState()),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                udpgw.clones.forEach { clone ->
                                    Column(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(vertical = 2.dp),
                                        verticalArrangement = Arrangement.spacedBy(2.dp),
                                    ) {
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            StateChip(clone.health)
                                            Text(
                                                clone.name,
                                                color = p.text,
                                                fontSize = 11.5.sp,
                                                fontWeight = FontWeight.SemiBold,
                                                modifier = Modifier.weight(1f),
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                            if (clone.verifiedAtMs > 0) {
                                                Text(
                                                    "verified",
                                                    color = p.green,
                                                    fontSize = 10.sp,
                                                    fontWeight = FontWeight.Bold,
                                                )
                                            }
                                        }
                                        if (clone.lastError.isNotBlank()) {
                                            Text(
                                                clone.lastError,
                                                color = p.red,
                                                fontSize = 10.sp,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                        when (udpgw.health) {
                            "degraded" -> Note(
                                "UDP is degraded: QUIC, HTTP/3, games and ordinary DNS may fail until a " +
                                    "clone's UDP gateway recovers.",
                                warn = true,
                            )

                            "unavailable" -> Note(
                                "UDP is unavailable: QUIC, HTTP/3, games and ordinary DNS may fail while " +
                                    "TCP can keep working.",
                                warn = true,
                            )

                            "checking" -> Note(
                                "UDP gateway capability is checked using actual application UDP replies; " +
                                    "no unsolicited Internet probe is sent.",
                            )
                        }
                        Text(
                            "A clone is verified only after a matching badvpn UDPGW reply. UDP errors affect " +
                                "UDP selection only and do not degrade TCP clone health. The local bridge " +
                                "remains loopback-only.",
                            color = p.muted,
                            fontSize = 11.sp,
                            lineHeight = 15.sp,
                        )
                    }
                }
            }

            "ping" -> {
                if (pinging && pingReport == null) {
                    item {
                        LoadingState(
                            title = "Running diagnostics",
                            text = "Probing the target through each available clone.",
                        )
                    }
                }
                if (pingReport != null) {
                    item {
                        val ok = pingReport.overall.ok
                        AppCard {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Icon(
                                    if (ok) Icons.Filled.CheckCircle else Icons.Filled.Error,
                                    contentDescription = null,
                                    tint = if (ok) p.green else p.red,
                                    modifier = Modifier.size(22.dp),
                                )
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        if (ok) "Reachable" else "Unreachable",
                                        color = p.text,
                                        fontSize = 14.sp,
                                        fontWeight = FontWeight.Bold,
                                    )
                                    Text(
                                        pingReport.message,
                                        color = p.muted,
                                        fontSize = 11.5.sp,
                                        lineHeight = 16.sp,
                                    )
                                }
                                Text(
                                    formatRtt(pingReport.overall.rttMs),
                                    color = if (ok) p.green else p.red,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.Bold,
                                    fontFamily = FontFamily.Monospace,
                                )
                            }
                            KeyValueRow("Target", pingReport.target, monospace = true)
                            KeyValueRow("Duration", "${pingReport.durationMs} ms")
                        }
                    }
                    if (pingReport.resolvers.isNotEmpty()) {
                        item {
                            Eyebrow("Resolvers", modifier = Modifier.padding(top = 4.dp, start = 2.dp))
                        }
                        items(pingReport.resolvers, key = { it.id + it.address }) { resolver ->
                            AppCard(padding = 12.dp) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Icon(
                                        if (resolver.ok) Icons.Filled.Speed else Icons.Filled.Error,
                                        contentDescription = null,
                                        tint = if (resolver.ok) p.green else p.red,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Column(Modifier.weight(1f)) {
                                        Text(
                                            resolver.name.ifBlank { resolver.address },
                                            color = p.text,
                                            fontSize = 13.sp,
                                            fontWeight = FontWeight.Bold,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            "${resolver.type.uppercase()} · ${resolver.address}",
                                            color = p.muted,
                                            fontSize = 10.5.sp,
                                            fontFamily = FontFamily.Monospace,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                    Chip(
                                        if (resolver.ok) formatRtt(resolver.rttMs) else "fail",
                                        color = if (resolver.ok) p.green else p.red,
                                        background = if (resolver.ok) p.greenSoft else p.redSoft,
                                    )
                                }
                                if (!resolver.ok && resolver.error.isNotBlank()) {
                                    Note(resolver.error, warn = true)
                                }
                                Text(
                                    "state ${resolver.state.ifBlank { "unknown" }} · score ${resolver.score} · " +
                                        "fail ${resolver.failures} (timeouts ${resolver.timeouts}, " +
                                        "soft ${resolver.softFailures})",
                                    color = p.muted,
                                    fontSize = 10.5.sp,
                                    lineHeight = 14.sp,
                                )
                            }
                        }
                    }
                    if (pingReport.clones.isNotEmpty()) {
                        item {
                            PillButton(
                                text = "View ${pingReport.clones.size} clone results",
                                onClick = { tab = "clones" },
                                kind = PillKind.SECONDARY,
                                compact = true,
                                height = 34.dp,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                } else if (!pinging) {
                    item {
                        Note("No diagnostics report yet. Tap Run diag to probe clones and resolvers.")
                    }
                }
            }
        }

        item { Spacer(Modifier.size(8.dp)) }
    }
}
