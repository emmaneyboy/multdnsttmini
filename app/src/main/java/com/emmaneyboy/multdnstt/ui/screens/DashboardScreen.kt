package com.emmaneyboy.multdnstt.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.data.LogRepository
import com.emmaneyboy.multdnstt.data.model.SmartPoolMode
import com.emmaneyboy.multdnstt.data.model.SmartPoolStrategy
import com.emmaneyboy.multdnstt.data.model.SplitMode
import com.emmaneyboy.multdnstt.data.model.Strategy
import com.emmaneyboy.multdnstt.engine.LogLine
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.AppLink
import com.emmaneyboy.multdnstt.ui.components.Chip
import com.emmaneyboy.multdnstt.ui.components.CopyButton
import com.emmaneyboy.multdnstt.ui.components.Dot
import com.emmaneyboy.multdnstt.ui.components.EmptyState
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.KeyValueRow
import com.emmaneyboy.multdnstt.ui.components.Note
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.components.ProgressBar
import com.emmaneyboy.multdnstt.ui.components.SectionCard
import com.emmaneyboy.multdnstt.ui.components.SpeedChart
import com.emmaneyboy.multdnstt.ui.components.StatTile
import com.emmaneyboy.multdnstt.ui.components.StateChip
import com.emmaneyboy.multdnstt.ui.components.stateColor
import com.emmaneyboy.multdnstt.ui.navigation.Routes
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.formatBytes
import com.emmaneyboy.multdnstt.util.formatCount
import com.emmaneyboy.multdnstt.util.formatDuration
import com.emmaneyboy.multdnstt.util.formatRate
import com.emmaneyboy.multdnstt.util.formatRtt
import com.emmaneyboy.multdnstt.vpn.VpnState
import kotlinx.coroutines.delay
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

@Composable
fun DashboardScreen(
    vm: MainViewModel,
    onNavigate: (String) -> Unit,
    onToggleVpn: () -> Unit,
) {
    val p = LocalPalette.current
    val state by vm.state.collectAsStateWithLifecycle()
    val vpnState by vm.vpnState.collectAsStateWithLifecycle()
    val telemetry by vm.telemetry.collectAsStateWithLifecycle()
    val speedHistory by vm.speedHistory.collectAsStateWithLifecycle()
    val logs by LogRepository.lines.collectAsStateWithLifecycle()

    val snapshot = telemetry.engine
    val clones = snapshot.clones
    val pool = snapshot.smartPool
    val usingTun = telemetry.tunRunning
    val txBytes = if (usingTun) telemetry.tunTxBytes else snapshot.totalTxBytes
    val rxBytes = if (usingTun) telemetry.tunRxBytes else snapshot.totalRxBytes
    val txBps = if (usingTun) telemetry.tunTxBps else snapshot.txBps
    val rxBps = if (usingTun) telemetry.tunRxBps else snapshot.rxBps
    val connected = vpnState is VpnState.Connected
    val settings = state.settings

    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(connected) {
        while (connected) {
            now = System.currentTimeMillis()
            delay(1000L)
        }
    }
    var strategyMenu by remember { mutableStateOf(false) }

    val statusTitle = when (vpnState) {
        is VpnState.Connected -> "Connected"
        VpnState.Connecting -> "Connecting…"
        is VpnState.Error -> "Connection error"
        else -> "Disconnected"
    }
    val statusSubtitle = when (val value = vpnState) {
        is VpnState.Connected ->
            "up ${formatDuration(now - value.since)} · ${value.cloneCount} " +
                "${if (value.cloneCount == 1) "clone" else "clones"} · " +
                "${formatCount(snapshot.activeConns)} active flows"
        VpnState.Connecting -> "Establishing transports and pinning UDP"
        is VpnState.Error -> value.message
        else -> "${state.profiles.size} ${if (state.profiles.size == 1) "profile" else "profiles"} · " +
            "${state.clones.count { it.enabled }} enabled"
    }
    val heroLabel = when {
        connected -> "Healthy"
        vpnState is VpnState.Connecting -> "Connecting"
        vpnState is VpnState.Error -> "Error"
        else -> "Offline"
    }
    val heroColor = when {
        connected -> p.green
        vpnState is VpnState.Connecting -> p.amber
        vpnState is VpnState.Error -> p.red
        else -> p.muted
    }
    val heroBg = when {
        connected -> p.greenSoft
        vpnState is VpnState.Connecting -> p.amberSoft
        vpnState is VpnState.Error -> p.redSoft
        else -> p.surface2
    }
    val orbBg = when {
        connected -> p.greenSoft
        vpnState is VpnState.Connecting -> p.amberSoft
        vpnState is VpnState.Error -> p.redSoft
        else -> p.surface3
    }
    val orbTint = when {
        connected -> p.green
        vpnState is VpnState.Connecting -> p.amber
        vpnState is VpnState.Error -> p.red
        else -> p.faint
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(top = 14.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            SectionCard {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Column(
                        modifier = Modifier
                            .size(48.dp)
                            .background(orbBg, RoundedCornerShape(16.dp)),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center,
                    ) {
                        Icon(
                            imageVector = Icons.Filled.Shield,
                            contentDescription = null,
                            tint = orbTint,
                            modifier = Modifier.size(25.dp),
                        )
                    }
                    Column(Modifier.weight(1f)) {
                        Text(
                            statusTitle,
                            color = p.text,
                            fontSize = 20.sp,
                            fontWeight = FontWeight.Bold,
                            letterSpacing = (-0.3).sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            statusSubtitle,
                            color = p.muted,
                            fontSize = 11.5.sp,
                            lineHeight = 15.sp,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Chip(heroLabel, color = heroColor, background = heroBg, dot = true)
                }

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(p.surface2, RoundedCornerShape(12.dp))
                        .border(1.dp, p.border, RoundedCornerShape(12.dp))
                        .padding(horizontal = 10.dp, vertical = 9.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    RateCell(
                        value = "↓ ${formatRate(rxBps)}",
                        label = "Download",
                        color = p.green,
                        modifier = Modifier.weight(1f),
                    )
                    RateCell(
                        value = "↑ ${formatRate(txBps)}",
                        label = "Upload",
                        color = p.blue,
                        modifier = Modifier.weight(1f),
                    )
                    RateCell(
                        value = formatBytes(rxBytes + txBytes),
                        label = "Session",
                        color = p.text,
                        modifier = Modifier.weight(1f),
                    )
                }

                SpeedChart(samples = speedHistory)

                if (vpnState is VpnState.Connecting) {
                    LinearProgressIndicator(
                        modifier = Modifier.fillMaxWidth(),
                        color = p.accentHi,
                        trackColor = p.surface3,
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    PillButton(
                        text = if (vpnState.isActive) "Disconnect" else "Connect",
                        onClick = onToggleVpn,
                        kind = if (vpnState.isActive) PillKind.DANGER else PillKind.PRIMARY,
                        icon = if (vpnState.isActive) Icons.Filled.Close else Icons.Filled.Bolt,
                        modifier = Modifier.weight(1.4f),
                        height = 44.dp,
                    )
                    PillButton(
                        text = "Reset",
                        onClick = { vm.resetTrafficStats() },
                        kind = PillKind.GHOST,
                        modifier = Modifier.weight(1f),
                        height = 44.dp,
                    )
                }
            }
        }

        if (state.profiles.isEmpty()) {
            item {
                SectionCard(title = "Quick start") {
                    EmptyState(
                        icon = Icons.Filled.Add,
                        title = "Add your first profile",
                        text = "Enter your dnstt domain, server public key and SSH credentials, then spawn clones.",
                        actionLabel = "Create profile",
                        onAction = { onNavigate(Routes.PROFILES) },
                    )
                }
            }
        }

        item {
            SectionCard(
                title = "Session",
                action = { Chip("VpnService", color = p.accentHi, background = p.accentSoft) },
            ) {
                val socksAddr = snapshot.socksAddr.ifBlank { "127.0.0.1:${settings.socksPort}" }
                val splitMode = SplitMode.fromWire(settings.splitMode)
                val splitLabel = when (splitMode) {
                    SplitMode.ALL -> "Off · all apps"
                    SplitMode.BYPASS -> "Bypass · ${settings.bypassPackages.size} apps"
                    SplitMode.ONLY -> "Only · ${settings.allowedPackages.size} apps"
                }
                val udpHealth = snapshot.udpgw.health.ifBlank {
                    if (snapshot.udpgw.enabled) "waiting" else "disabled"
                }
                val shareOn = settings.share.enabled && connected
                KeyValueRow("Traffic mode", if (usingTun) "Full TUN / VPN" else "SOCKS proxy only")
                KeyValueRow(
                    label = "SOCKS5",
                    value = socksAddr,
                    monospace = true,
                    trailing = {
                        CopyButton(
                            value = socksAddr,
                            description = "Copy SOCKS5 address",
                            onCopied = { vm.notifyActionCompleted("SOCKS5 address copied") },
                        )
                    },
                )
                KeyValueRow("Split tunnel", splitLabel)
                KeyValueRow(
                    label = "UDP gateway",
                    value = "${snapshot.udpgw.pinnedCloneName.ifBlank { "not pinned" }} · ${settings.udpgwPort}",
                    valueColor = stateColor(udpHealth),
                )
                KeyValueRow(
                    label = "Share",
                    value = if (shareOn) {
                        "On · ${snapshot.share.address.ifBlank { "LAN" }}"
                    } else {
                        "Off · loopback only"
                    },
                    valueColor = if (shareOn) p.green else p.muted,
                    trailing = { AppLink("Manage", { onNavigate(Routes.HOTSHARE) }) },
                )
                KeyValueRow("MTU", settings.mtu.toString())
            }
        }

        item {
            SectionCard(
                title = "Routing pipeline",
                action = { Chip("Two planes", color = p.green, background = p.greenSoft, dot = true) },
            ) {
                val strategy = Strategy.fromWire(settings.strategy)
                PlaneCard {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Eyebrow("Clone Plane", modifier = Modifier.weight(1f), color = p.accentHi)
                        Chip(
                            strategy.label.substringBefore(" ("),
                            color = p.accentHi,
                            background = p.accentSoft,
                        )
                    }
                    Text(
                        "Clone Load Balancer",
                        color = p.text,
                        fontSize = 13.5.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        "${snapshot.active}/${snapshot.total} eligible · ${snapshot.healthy} healthy · " +
                            "${clones.count { it.state == "degraded" }} degraded",
                        color = p.muted,
                        fontSize = 11.5.sp,
                    )
                    val cloneRows = clones.sortedBy { it.name }.take(4)
                    if (cloneRows.isEmpty()) {
                        Text(
                            "No clones are running yet.",
                            color = p.muted,
                            fontSize = 11.5.sp,
                        )
                    } else {
                        cloneRows.forEachIndexed { index, clone ->
                            if (index > 0) HorizontalDivider(color = p.border)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Dot(stateColor(clone.state), size = 7.dp)
                                Text(
                                    clone.name,
                                    color = p.text,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    modifier = Modifier.weight(1f),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    formatRtt(clone.latencyMs),
                                    color = p.muted,
                                    fontSize = 11.sp,
                                    fontFamily = FontFamily.Monospace,
                                )
                                StateChip(clone.state)
                            }
                        }
                    }
                    val skippedCount = snapshot.balancer.skipped.size
                    PlaneLast(
                        "Last pick: ${snapshot.balancer.picked.ifBlank { "none yet" }} · " +
                            if (skippedCount > 0) "$skippedCount skipped" else "${snapshot.balancer.candidates} candidates",
                    )
                    AppLink("Open clones →", { onNavigate(Routes.CLONES) })
                }

                Spacer(Modifier.size(2.dp))

                PlaneCard {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Eyebrow("Resolver Plane", modifier = Modifier.weight(1f), color = p.accentHi)
                        Chip("Shared", color = p.green, background = p.greenSoft, dot = true)
                    }
                    Text(
                        "Shared Resolver Pool",
                        color = p.text,
                        fontSize = 13.5.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        "${pool.active}/${pool.total} active · ${pool.healthy} healthy · " +
                            "${pool.degraded} degraded · ${pool.backoff} backoff",
                        color = p.muted,
                        fontSize = 11.5.sp,
                    )
                    val resolverRows = snapshot.resolvers.sortedByDescending { it.poolScore }.take(4)
                    if (resolverRows.isEmpty()) {
                        Text(
                            "No resolver telemetry yet.",
                            color = p.muted,
                            fontSize = 11.5.sp,
                        )
                    } else {
                        resolverRows.forEachIndexed { index, resolver ->
                            if (index > 0) HorizontalDivider(color = p.border)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Dot(stateColor(resolver.poolState), size = 6.dp)
                                Text(
                                    resolver.name.ifBlank { resolver.address },
                                    color = p.text,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    modifier = Modifier.weight(1f),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    String.format(Locale.US, "%.1f", resolver.poolScore),
                                    color = p.muted,
                                    fontSize = 11.sp,
                                    fontFamily = FontFamily.Monospace,
                                )
                                ProgressBar(
                                    fraction = (resolver.poolScore / 100.0).toFloat(),
                                    modifier = Modifier.width(54.dp),
                                    color = stateColor(resolver.poolState),
                                    height = 5.dp,
                                )
                            }
                        }
                    }
                    PlaneLast(
                        "Best ${pool.bestResolver.ifBlank { "—" }} " +
                            "(${String.format(Locale.US, "%.1f", pool.bestScore)}) · " +
                            "worst ${pool.worstResolver.ifBlank { "—" }} " +
                            "(${String.format(Locale.US, "%.1f", pool.worstScore)})",
                    )
                    AppLink("Open resolver pool →", { onNavigate(Routes.RESOLVERS) })
                }
            }
        }

        item {
            SectionCard(
                title = "Smart Resolver Pool",
                subtitle = "${SmartPoolMode.fromWire(pool.mode).label} · " +
                    "${SmartPoolStrategy.fromWire(pool.strategy).label} · always on",
                action = { StateChip(pool.backend.ifBlank { "idle" }) },
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    StatTile("Active", "${pool.active}/${pool.total}", Modifier.weight(1f))
                    StatTile("Healthy", pool.healthy.toString(), Modifier.weight(1f), accent = p.green)
                    StatTile("Queries", formatCount(pool.queries), Modifier.weight(1f))
                    StatTile("Max hedge", "×${pool.queryDuplication}", Modifier.weight(1f))
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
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
                    StatTile(
                        "Timeouts",
                        formatCount(pool.timeouts),
                        Modifier.weight(1f),
                        accent = if (pool.timeouts > 0) p.red else p.text,
                    )
                    StatTile(
                        "Limited",
                        formatCount(pool.rateLimited),
                        Modifier.weight(1f),
                        accent = if (pool.rateLimited > 0) p.amber else p.text,
                    )
                }
                if (SmartPoolMode.fromWire(pool.mode) == SmartPoolMode.SHARED) {
                    Note(
                        "Source: ${pool.sharedSource.ifBlank { "unknown" }} · " +
                            "${pool.sharedCandidates} candidates · ${pool.eligible} eligible · " +
                            "${pool.inflight}/${pool.poolMaxConcurrent} in flight",
                    )
                }
                if (pool.bestResolver.isNotBlank() || pool.worstResolver.isNotBlank()) {
                    Note(
                        "Best: ${pool.bestResolver.ifBlank { "—" }} " +
                            "(${String.format(Locale.US, "%.1f", pool.bestScore)}) · " +
                            "Worst: ${pool.worstResolver.ifBlank { "—" }} " +
                            "(${String.format(Locale.US, "%.1f", pool.worstScore)})",
                    )
                }
                if (pool.backend == "backing_off") {
                    Note(
                        "Every resolver is cooling down; the pool still serves from the least-bad one while background probes test recovery.",
                        warn = true,
                    )
                }
                if (pool.lastDecision.isNotBlank()) {
                    Text(
                        pool.lastDecision,
                        color = p.muted,
                        fontSize = 10.5.sp,
                        lineHeight = 14.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        item {
            SectionCard(
                title = "Clones",
                subtitle = "${clones.count { it.enabled }} enabled · " +
                    "${clones.count { it.state == "healthy" }} healthy",
                action = { AppLink("Manage →", { onNavigate(Routes.CLONES) }) },
            ) {
                if (clones.isEmpty()) {
                    Text(
                        "No clones are running yet. Create a profile and spawn clones.",
                        color = p.muted,
                        fontSize = 11.5.sp,
                    )
                } else {
                    val sorted = clones.sortedBy { it.name }
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(max = 224.dp)
                            .verticalScroll(rememberScrollState()),
                    ) {
                        sorted.forEachIndexed { index, clone ->
                            if (index > 0) {
                                HorizontalDivider(color = p.border)
                            }
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                StateChip(clone.state)
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        clone.name,
                                        color = p.text,
                                        fontSize = 12.5.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        "${clone.resolver.ifBlank { "—" }} · ${formatRtt(clone.latencyMs)}",
                                        color = p.muted,
                                        fontSize = 10.5.sp,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        "pool ${formatCount(clone.poolQueries)} q · capacity " +
                                            "${String.format(Locale.US, "%.0f%%", clone.poolCapacityUsage * 100.0)}",
                                        color = p.faint,
                                        fontSize = 10.sp,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                Column(horizontalAlignment = Alignment.End) {
                                    Text(
                                        formatBytes(clone.totalBytes),
                                        color = p.text,
                                        fontSize = 11.5.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                    Text(
                                        formatRate(clone.txBps + clone.rxBps),
                                        color = p.muted,
                                        fontSize = 10.5.sp,
                                    )
                                }
                            }
                        }
                    }
                }
                HorizontalDivider(color = p.border)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "Quick add",
                        color = p.muted,
                        fontSize = 11.5.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f),
                    )
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        listOf(1, 3, 5).forEach { count ->
                            PillButton(
                                text = "+$count",
                                onClick = { vm.addClonesFromActive(count) },
                                kind = PillKind.SECONDARY,
                                compact = true,
                                height = 30.dp,
                            )
                        }
                    }
                }
            }
        }

        item {
            SectionCard(
                title = "Recent activity",
                action = { AppLink("Logs →", { onNavigate(Routes.LOGS) }) },
            ) {
                val recent = logs.takeLast(5).asReversed()
                if (recent.isEmpty()) {
                    Text(
                        "No activity yet. Connect or run diagnostics to populate the log.",
                        color = p.muted,
                        fontSize = 11.5.sp,
                        lineHeight = 16.sp,
                    )
                } else {
                    recent.forEachIndexed { index, line ->
                        if (index > 0) HorizontalDivider(color = p.border)
                        ActivityRow(line)
                    }
                }
            }
        }
    }
}

@Composable
private fun RateCell(
    value: String,
    label: String,
    color: Color,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    Column(modifier = modifier) {
        Text(
            value,
            color = color,
            fontSize = 14.5.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = (-0.3).sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            label.uppercase(),
            color = p.muted,
            fontSize = 9.5.sp,
            fontWeight = FontWeight.Medium,
            letterSpacing = 0.4.sp,
            maxLines = 1,
        )
    }
}

@Composable
private fun PlaneCard(content: @Composable ColumnScope.() -> Unit) {
    val p = LocalPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(p.surface2, RoundedCornerShape(12.dp))
            .border(1.dp, p.border, RoundedCornerShape(12.dp))
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
        content = content,
    )
}

@Composable
private fun PlaneLast(text: String) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(8.dp)
    Text(
        text,
        modifier = Modifier
            .fillMaxWidth()
            .background(p.surface, shape)
            .border(1.dp, p.border, shape)
            .padding(horizontal = 9.dp, vertical = 7.dp),
        color = p.muted,
        fontSize = 11.sp,
        lineHeight = 15.sp,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )
}

@Composable
private fun ActivityRow(line: LogLine) {
    val p = LocalPalette.current
    val levelColor = when (line.level) {
        "error" -> p.red
        "warn" -> p.amber
        "info" -> p.blue
        else -> p.faint
    }
    val time = remember(line.t) {
        SimpleDateFormat("HH:mm:ss", Locale.US).format(Date(line.t))
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 6.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Dot(levelColor, Modifier.padding(top = 4.dp), size = 6.dp)
        Column(Modifier.weight(1f)) {
            Text(
                line.msg,
                color = p.text,
                fontSize = 11.5.sp,
                lineHeight = 15.sp,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                "${line.scope} · ${line.level.uppercase()}",
                color = p.faint,
                fontSize = 9.5.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 0.4.sp,
                maxLines = 1,
            )
        }
        Text(
            time,
            color = p.faint,
            fontSize = 10.sp,
            fontFamily = FontFamily.Monospace,
        )
    }
}
