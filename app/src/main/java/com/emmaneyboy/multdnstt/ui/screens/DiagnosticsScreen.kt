package com.emmaneyboy.multdnstt.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.NetworkCheck
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Speed
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.data.model.BalancerProfile
import com.emmaneyboy.multdnstt.data.model.SmartPoolMode
import com.emmaneyboy.multdnstt.data.model.SmartPoolStrategy
import com.emmaneyboy.multdnstt.data.model.Strategy
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.KeyValueRow
import com.emmaneyboy.multdnstt.ui.components.LabeledField
import com.emmaneyboy.multdnstt.ui.components.SectionCard
import com.emmaneyboy.multdnstt.ui.components.LoadingState
import com.emmaneyboy.multdnstt.ui.components.StateChip
import com.emmaneyboy.multdnstt.util.formatCount
import com.emmaneyboy.multdnstt.util.formatRtt
import java.util.Locale

@Composable
fun DiagnosticsScreen(vm: MainViewModel) {
    val state by vm.state.collectAsStateWithLifecycle()
    val report by vm.pingReport.collectAsStateWithLifecycle()
    val pinging by vm.pinging.collectAsStateWithLifecycle()
    val telemetry by vm.telemetry.collectAsStateWithLifecycle()

    var target by remember { mutableStateOf(state.settings.keepAliveTarget) }
    val snapshot = telemetry.engine

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            SectionCard(
                title = "Reachability test",
                subtitle = "Measures RTT per clone and per resolver without restarting anything.",
            ) {
                LabeledField(
                    "Keep-alive / probe target",
                    target,
                    { target = it },
                    placeholder = "1.1.1.1:443",
                    supportingText = "SSH direct-tcpip channel is opened to this host:port through each clone",
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val primary = Icons.Filled.NetworkCheck
                    Button(
                        enabled = !pinging,
                        onClick = { vm.runPing(target) },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        if (pinging) {
                            CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                            Spacer(Modifier.width(6.dp))
                        } else {
                            Icon(primary, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(4.dp))
                        }
                        Text(if (pinging) "Probing…" else "Run diagnostics")
                    }
                }

            }
        }

        if (pinging && report == null) {
            item {
                LoadingState(
                    title = "Running diagnostics",
                    text = "Probing the target through each available clone.",
                )
            }
        }

        item {
            val pool = snapshot.smartPool
            SectionCard(
                title = "Smart Resolver Pool",
                subtitle = "Smart Pool Only: the single path for all DNS query distribution.",
                action = { StateChip(pool.backend.ifBlank { "idle" }) },
            ) {
                KeyValueRow("Mode", SmartPoolMode.fromWire(pool.mode).label)
                KeyValueRow("Strategy", SmartPoolStrategy.fromWire(pool.strategy).label)
                KeyValueRow("State", pool.backend.ifBlank { "idle" })
                KeyValueRow(
                    "Active / Total",
                    "${pool.active}/${pool.total} · ${pool.healthy} healthy, ${pool.degraded} degraded, ${pool.backoff} backoff",
                )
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
                    "dup ×${pool.queryDuplication} · max ${pool.maxConcurrent} in-flight/resolver · " +
                        "probe ${pool.probeIntervalSec}s/${pool.degradedProbeIntervalSec}s degraded · " +
                        "recovery ${pool.recoveryCooldownSec}s",
                )
                if (pool.lastDecision.isNotBlank()) {
                    KeyValueRow("Last decision", pool.lastDecision)
                }
                if (pool.backend == "backing_off") {
                    Text(
                        "All resolvers are cooling down; the pool still serves from the least-bad one while background probes test recovery.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.tertiary,
                    )
                }
            }
        }

        if (snapshot.resolvers.isNotEmpty()) {
            item {
                Text("Resolver pool table (live)", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(top = 4.dp))
            }
            items(snapshot.resolvers, key = { it.id + it.address }) { resolver ->
                val nowMs = System.currentTimeMillis()
                val backoffRemainingMs = if (resolver.backoffUntilMs > nowMs) {
                    resolver.backoffUntilMs - nowMs
                } else {
                    0L
                }
                SectionCard {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        StateChip(resolver.poolState.ifBlank { "unknown" })
                        Spacer(Modifier.width(8.dp))
                        Column(Modifier.weight(1f)) {
                            Text(resolver.name.ifBlank { resolver.address }, style = MaterialTheme.typography.bodyMedium)
                            Text(
                                "${resolver.type.uppercase()} · ${resolver.address}" +
                                    if (resolver.global) " · global" else " · per-clone",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Text(
                            "score " + String.format(Locale.US, "%.1f", resolver.poolScore),
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                    Text(
                        "capacity " + String.format(Locale.US, "%.1f", resolver.capacityQps) +
                            " qps · recent " + String.format(Locale.US, "%.2f", resolver.recentQps) +
                            " qps · in-flight ${resolver.inflight}" +
                            " · RTT ${formatRtt(resolver.rttMs)}" +
                            " · success " + String.format(
                                Locale.US,
                                "%.0f%%",
                                (if (resolver.poolSuccessRate > 0.0) resolver.poolSuccessRate else resolver.successRate) * 100.0,
                            ),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    Text(
                        "queries ${formatCount(resolver.poolQueries)}" +
                            " · ok ${formatCount(resolver.poolSuccesses)}" +
                            " · fail ${formatCount(resolver.poolFailures)}" +
                            " · rate-limited ${formatCount(resolver.rateLimited)}" +
                            " · pool timeouts ${formatCount(resolver.poolTimeouts)}",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    val backoffText = if (backoffRemainingMs > 0) {
                        "${(backoffRemainingMs + 999) / 1000}s remaining"
                    } else {
                        "none"
                    }
                    val errorText = resolver.lastError.ifBlank {
                        resolver.cooldownReason.ifBlank { "none" }
                    }
                    Text(
                        "backoff $backoffText · last error $errorText",
                        style = MaterialTheme.typography.labelSmall,
                        color = if (resolver.lastError.isNotBlank() || resolver.cooldownReason.isNotBlank()) {
                            MaterialTheme.colorScheme.error
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                    )
                }
            }
        }

        if (report != null) {
            item {
                SectionCard(title = "Overall") {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(
                            if (report!!.overall.ok) Icons.Filled.CheckCircle else Icons.Filled.Error,
                            contentDescription = null,
                            tint = if (report!!.overall.ok) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                        )
                        Spacer(Modifier.width(8.dp))
                        Column(Modifier.weight(1f)) {
                            Text(
                                if (report!!.overall.ok) "Reachable" else "Unreachable",
                                style = MaterialTheme.typography.titleSmall,
                            )
                            Text(
                                report!!.message,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Text(formatRtt(report!!.overall.rttMs), style = MaterialTheme.typography.titleMedium)
                    }
                    KeyValueRow("Target", report!!.target)
                    KeyValueRow("Duration", "${report!!.durationMs} ms")
                }
            }

            if (report!!.clones.isNotEmpty()) {
                item {
                    Text("Clones", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(top = 4.dp))
                }
                items(report!!.clones, key = { it.id }) { result ->
                    SectionCard {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            StateChip(result.state.ifBlank { if (result.ok) "healthy" else "quarantined" })
                            Spacer(Modifier.width(8.dp))
                            Text(result.name, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                            Text(
                                if (result.ok) formatRtt(result.rttMs) else "failed",
                                style = MaterialTheme.typography.labelMedium,
                                color = if (result.ok) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                            )
                        }
                        if (!result.ok && result.error.isNotBlank()) {
                            Text(
                                result.error,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                        Text(
                            "resolver ${result.resolver.ifBlank { "—" }} · score ${result.score} · " +
                                "fail streak ${result.failureStreak} · soft ${result.softFailures}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        snapshot.clones.firstOrNull { it.id == result.id }?.let { clone ->
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                StateChip(clone.udpgwHealth)
                                Spacer(Modifier.width(8.dp))
                                Text("UDPGW capability", style = MaterialTheme.typography.labelSmall)
                            }
                            if (clone.udpgwLastError.isNotBlank()) {
                                Text(
                                    clone.udpgwLastError,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.error,
                                )
                            }
                        }
                        if (result.lastError.isNotBlank() && result.lastError != result.error) {
                            Text(
                                result.lastError,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                        if (result.state != "healthy") {
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                TextButton(onClick = { vm.recoverClone(result.id) }) {
                                    Icon(Icons.Filled.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("Recover / re-probe clone")
                                }
                            }
                        }
                    }
                }
            }

            if (report!!.resolvers.isNotEmpty()) {
                item {
                    Text("Resolvers", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(top = 4.dp))
                }
                items(report!!.resolvers, key = { it.id + it.address }) { resolver ->
                    SectionCard {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(
                                if (resolver.ok) Icons.Filled.Speed else Icons.Filled.Error,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                                tint = if (resolver.ok) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                            )
                            Spacer(Modifier.width(8.dp))
                            Column(Modifier.weight(1f)) {
                                Text(resolver.name, style = MaterialTheme.typography.bodyMedium)
                                Text(
                                    "${resolver.type.uppercase()} · ${resolver.address}",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Text(if (resolver.ok) formatRtt(resolver.rttMs) else "fail")
                        }
                        if (!resolver.ok && resolver.error.isNotBlank()) {
                            Text(
                                resolver.error,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                        Text(
                            "state ${resolver.state.ifBlank { "unknown" }} · score ${resolver.score} · " +
                                "fail ${resolver.failures} (timeouts ${resolver.timeouts}, soft ${resolver.softFailures})",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }

        item {
            val balancer = snapshot.balancer
            SectionCard(
                title = "Load balancer",
                subtitle = "Why the last connection went where it did.",
            ) {
                KeyValueRow("Strategy", Strategy.fromWire(balancer.strategy.ifBlank { snapshot.strategy }).label)
                KeyValueRow("Failure sensitivity", BalancerProfile.fromWire(balancer.profile).label)
                KeyValueRow(
                    "Candidates",
                    "${balancer.candidates} (${balancer.healthy} healthy, ${balancer.degraded} degraded)",
                )
                KeyValueRow("Last pick", balancer.picked.ifBlank { "none yet" })
                if (balancer.reason.isNotBlank()) {
                    Text(
                        balancer.reason,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (balancer.skipped.isNotEmpty()) {
                    Text("Skipped clones", style = MaterialTheme.typography.labelLarge)
                    balancer.skipped.forEach { skip ->
                        KeyValueRow(skip.name, skip.reason)
                    }
                }
            }
        }

        item {
            SectionCard(title = "UDP gateway") {
                val udpgw = snapshot.udpgw
                Row(verticalAlignment = Alignment.CenterVertically) {
                    StateChip(udpgw.health.ifBlank { if (udpgw.enabled) "unavailable" else "disabled" })
                    Spacer(Modifier.width(8.dp))
                    Text("UDP path health", style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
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
                    Text(
                        snapshot.mappedDnsLastError,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                if (udpgw.lastError.isNotBlank()) {
                    Text(udpgw.lastError, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.error)
                }
                if (udpgw.clones.isNotEmpty()) {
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
                                    .heightIn(min = 48.dp),
                                verticalArrangement = Arrangement.Center,
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    StateChip(clone.health)
                                    Spacer(Modifier.width(8.dp))
                                    Text(
                                        clone.name,
                                        style = MaterialTheme.typography.labelMedium,
                                        modifier = Modifier.weight(1f),
                                        maxLines = 1,
                                    )
                                    if (clone.verifiedAtMs > 0) Text("verified", style = MaterialTheme.typography.labelSmall)
                                }
                                if (clone.lastError.isNotBlank()) {
                                    Text(
                                        clone.lastError,
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.error,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }
                    }
                }
                when (udpgw.health) {
                    "degraded" -> Text(
                        "UDP is degraded: QUIC, HTTP/3, games and ordinary DNS may fail until a clone's UDP gateway recovers.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )

                    "unavailable" -> Text(
                        "UDP is unavailable: QUIC, HTTP/3, games and ordinary DNS may fail while TCP can keep working.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )

                    "checking" -> Text(
                        "UDP gateway capability is checked using actual application UDP replies; no unsolicited Internet probe is sent.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                Text(
                    "A clone is verified only after a matching badvpn UDPGW reply. UDP errors affect UDP selection only and do not degrade TCP clone health. The local bridge remains loopback-only.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        item { Spacer(Modifier.size(24.dp)) }
    }
}
