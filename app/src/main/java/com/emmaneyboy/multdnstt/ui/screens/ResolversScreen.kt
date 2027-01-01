package com.emmaneyboy.multdnstt.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Dns
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.data.model.ResolverEntry
import com.emmaneyboy.multdnstt.data.model.SmartPoolMode
import com.emmaneyboy.multdnstt.data.model.SmartPoolStrategy
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.AppCard
import com.emmaneyboy.multdnstt.ui.components.AppChip
import com.emmaneyboy.multdnstt.ui.components.AppLink
import com.emmaneyboy.multdnstt.ui.components.AppSwitch
import com.emmaneyboy.multdnstt.ui.components.Chip
import com.emmaneyboy.multdnstt.ui.components.ChipRow
import com.emmaneyboy.multdnstt.ui.components.CircleIconButton
import com.emmaneyboy.multdnstt.ui.components.ConfirmDialog
import com.emmaneyboy.multdnstt.ui.components.EmptyState
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.Note
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.components.ProgressBar
import com.emmaneyboy.multdnstt.ui.components.StatTile
import com.emmaneyboy.multdnstt.ui.components.StateChip
import com.emmaneyboy.multdnstt.ui.components.stateColor
import com.emmaneyboy.multdnstt.ui.dialogs.ResolverDialog
import com.emmaneyboy.multdnstt.ui.navigation.Routes
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.formatCount
import com.emmaneyboy.multdnstt.util.formatRtt
import java.util.Locale

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ResolversScreen(vm: MainViewModel, onNavigate: (String) -> Unit) {
    val p = LocalPalette.current
    val state by vm.state.collectAsStateWithLifecycle()
    val telemetry by vm.telemetry.collectAsStateWithLifecycle()
    val ping = vm.pingReport.collectAsStateWithLifecycle().value
    val resolverRtt = ping?.resolvers?.associateBy { it.address }.orEmpty()
    val resolverHealth = telemetry.engine.resolvers.associateBy { it.address }
    val pool = telemetry.engine.smartPool

    var creating by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf<ResolverEntry?>(null) }
    var deleting by remember { mutableStateOf<ResolverEntry?>(null) }
    var filter by remember { mutableStateOf("all") }
    val filteredResolvers = remember(state.resolvers, filter) {
        state.resolvers.filter { resolver ->
            when (filter) {
                "enabled" -> resolver.enabled
                "disabled" -> !resolver.enabled
                else -> true
            }
        }
    }
    val enabledCount = state.resolvers.count { it.enabled }
    val disabledCount = state.resolvers.count { !it.enabled }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp),
        contentPadding = PaddingValues(top = 14.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            PageHeader(
                title = "Resolvers",
                subtitle = "Shared UDP pool for every clone",
                trailing = {
                    PillButton(
                        text = "Add",
                        onClick = { creating = true },
                        kind = PillKind.PRIMARY,
                        icon = Icons.Filled.Add,
                        compact = true,
                        height = 34.dp,
                    )
                },
            )
        }

        item {
            AppCard {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Eyebrow("Shared Resolver Pool", modifier = Modifier.weight(1f))
                    StateChip(pool.backend.ifBlank { "idle" })
                    Spacer(Modifier.width(8.dp))
                    AppLink("Pool policy", { onNavigate(Routes.SETTINGS) })
                }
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
                Note(
                    "Best ${pool.bestResolver.ifBlank { "—" }} " +
                        "(${String.format(Locale.US, "%.1f", pool.bestScore)}) · " +
                        "worst ${pool.worstResolver.ifBlank { "—" }} " +
                        "(${String.format(Locale.US, "%.1f", pool.worstScore)}) · " +
                        "${SmartPoolMode.fromWire(pool.mode).label} · " +
                        "${SmartPoolStrategy.fromWire(pool.strategy).label} · hedge up to ×${pool.queryDuplication}",
                )
                if (pool.backend == "backing_off") {
                    Note(
                        "Every resolver is cooling down; the pool still serves from the least-bad one while background probes test recovery.",
                        warn = true,
                    )
                }
            }
        }

        item {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                ChipRow(
                    items = listOf(
                        "all" to "All (${state.resolvers.size})",
                        "enabled" to "Enabled ($enabledCount)",
                        "disabled" to "Disabled ($disabledCount)",
                    ),
                    selected = filter,
                    onSelect = { filter = it },
                )
                val presets = vm.availablePresets()
                if (presets.isNotEmpty()) {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Eyebrow("Quick add")
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            presets.forEach { preset ->
                                AppChip(
                                    text = "+ ${preset.name}",
                                    selected = false,
                                    onClick = { vm.addPresets(listOf(preset)) },
                                )
                            }
                        }
                    }
                }
            }
        }

        if (state.resolvers.isEmpty()) {
            item {
                AppCard {
                    EmptyState(
                        icon = Icons.Filled.Dns,
                        title = "No resolvers",
                        text = "Add at least one DNS resolver before connecting.",
                        actionLabel = "Add resolver",
                        onAction = { creating = true },
                    )
                }
            }
        } else {
            if (filteredResolvers.isEmpty()) {
                item {
                    AppCard {
                        EmptyState(
                            icon = Icons.Filled.Dns,
                            title = "No resolvers match",
                            text = "Choose another filter or add a resolver.",
                            actionLabel = "Show all",
                            onAction = { filter = "all" },
                        )
                    }
                }
            }
            items(filteredResolvers, key = { it.id }) { resolver ->
                val health = resolverHealth[resolver.address]
                val rtt = resolverRtt[resolver.address]
                AppCard {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                resolver.name.ifBlank { resolver.address },
                                color = p.text,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Bold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                resolver.address,
                                color = p.muted,
                                fontSize = 11.sp,
                                fontFamily = FontFamily.Monospace,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Chip(resolver.type.uppercase(), color = p.accentHi, background = p.accentSoft)
                        Spacer(Modifier.width(6.dp))
                        AppSwitch(
                            checked = resolver.enabled,
                            onCheckedChange = { vm.setResolverEnabled(resolver.id, it) },
                        )
                    }
                    if (health != null) {
                        val success = if (health.poolSuccessRate > 0.0) {
                            health.poolSuccessRate
                        } else {
                            health.successRate
                        }
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            StateChip(health.poolState.ifBlank { "unknown" })
                            Text(
                                "score " + String.format(Locale.US, "%.1f", health.poolScore),
                                color = p.muted,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.weight(1f),
                            )
                            Text(
                                "RTT ${formatRtt(health.rttMs)} · " +
                                    String.format(Locale.US, "%.0f%%", success * 100.0) + " ok",
                                color = p.text,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                            )
                        }
                        val scoreColor = if (health.poolState == "healthy") null else stateColor(health.poolState)
                        ProgressBar(
                            fraction = (health.poolScore / 100.0).toFloat(),
                            modifier = Modifier.fillMaxWidth(),
                            color = scoreColor,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            StatTile(
                                "Capacity",
                                String.format(Locale.US, "%.1f", health.capacityQps) + " qps",
                                Modifier.weight(1f),
                            )
                            StatTile(
                                "Recent",
                                String.format(Locale.US, "%.2f", health.recentQps) + " qps",
                                Modifier.weight(1f),
                            )
                            StatTile("In-flight", health.inflight.toString(), Modifier.weight(1f))
                            StatTile("Limited", health.rateLimited.toString(), Modifier.weight(1f))
                        }
                        Text(
                            "queries ${formatCount(health.poolQueries)} · " +
                                "ok ${formatCount(health.poolSuccesses)} · " +
                                "fail ${formatCount(health.poolFailures)}",
                            color = p.muted,
                            fontSize = 10.5.sp,
                        )
                        if (health.lastError.isNotBlank()) {
                            Note(health.lastError, warn = true)
                        }
                    } else {
                        Note(
                            if (rtt != null) {
                                "Last probe: ${formatRtt(rtt.rttMs)}${if (rtt.ok) "" else " · ${rtt.error}"}"
                            } else {
                                "Not probed yet — connect and run diagnostics to measure health."
                            },
                        )
                    }
                    HorizontalDivider(color = p.border)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            if (health != null) {
                                "Used by ${health.activeClones} ${if (health.activeClones == 1) "clone" else "clones"}"
                            } else if (resolver.enabled) {
                                "Enabled"
                            } else {
                                "Disabled"
                            },
                            color = p.muted,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f),
                        )
                        CircleIconButton(
                            icon = Icons.Filled.Edit,
                            contentDescription = "Edit",
                            onClick = { editing = resolver },
                            size = 34.dp,
                            background = p.surface2,
                            tint = p.text,
                        )
                        Spacer(Modifier.width(6.dp))
                        CircleIconButton(
                            icon = Icons.Filled.Delete,
                            contentDescription = "Delete resolver",
                            onClick = { deleting = resolver },
                            size = 34.dp,
                            background = p.redSoft,
                            tint = p.red,
                        )
                    }
                }
            }
        }
    }

    if (creating) {
        ResolverDialog(
            initial = null,
            onDismiss = { creating = false },
            onSave = {
                vm.saveResolver(it)
                creating = false
            },
        )
    }
    editing?.let { resolver ->
        ResolverDialog(
            initial = resolver,
            onDismiss = { editing = null },
            onSave = {
                vm.saveResolver(it)
                editing = null
            },
        )
    }
    deleting?.let { resolver ->
        ConfirmDialog(
            title = "Delete resolver?",
            text = "“${resolver.name}” will be removed from every profile and clone assignment.",
            confirmLabel = "Delete",
            onConfirm = { vm.deleteResolver(resolver.id) },
            onDismiss = { deleting = null },
        )
    }
}
