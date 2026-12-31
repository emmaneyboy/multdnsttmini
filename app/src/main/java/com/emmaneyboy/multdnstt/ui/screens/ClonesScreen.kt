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
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.DeleteSweep
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.NetworkCheck
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.data.model.BalancerProfile
import com.emmaneyboy.multdnstt.data.model.CloneSpec
import com.emmaneyboy.multdnstt.data.model.Profile
import com.emmaneyboy.multdnstt.data.model.Strategy
import com.emmaneyboy.multdnstt.engine.CloneSnapshot
import com.emmaneyboy.multdnstt.engine.EngineConfigFactory
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.AppCard
import com.emmaneyboy.multdnstt.ui.components.AppLink
import com.emmaneyboy.multdnstt.ui.components.AppSwitch
import com.emmaneyboy.multdnstt.ui.components.Chip
import com.emmaneyboy.multdnstt.ui.components.ChipRow
import com.emmaneyboy.multdnstt.ui.components.CircleIconButton
import com.emmaneyboy.multdnstt.ui.components.CloneCard as CloneCardSurface
import com.emmaneyboy.multdnstt.ui.components.CompactTextField
import com.emmaneyboy.multdnstt.ui.components.ConfirmDialog
import com.emmaneyboy.multdnstt.ui.components.EmptyState
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.Note
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.components.SelectField
import com.emmaneyboy.multdnstt.ui.components.StatTile
import com.emmaneyboy.multdnstt.ui.components.StateChip
import com.emmaneyboy.multdnstt.ui.dialogs.AddCloneDialog
import com.emmaneyboy.multdnstt.ui.dialogs.CloneDialog
import com.emmaneyboy.multdnstt.ui.navigation.Routes
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.formatBytes
import com.emmaneyboy.multdnstt.util.formatDuration
import com.emmaneyboy.multdnstt.util.formatRate
import com.emmaneyboy.multdnstt.util.formatRtt
import java.util.Locale

@Composable
fun ClonesScreen(vm: MainViewModel, onNavigate: (String) -> Unit) {
    val p = LocalPalette.current
    val state by vm.state.collectAsStateWithLifecycle()
    val telemetry by vm.telemetry.collectAsStateWithLifecycle()
    val pinging by vm.pinging.collectAsStateWithLifecycle()
    val snapshots = telemetry.engine.clones.associateBy { it.id }
    val resolved = remember(state) { EngineConfigFactory.resolve(state).associateBy { it.spec.id } }
    val balancer = telemetry.engine.balancer
    val strategy = Strategy.fromWire(state.settings.strategy)
    val profile = BalancerProfile.fromWire(state.settings.balancerProfile)

    var showAdd by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf<CloneSpec?>(null) }
    var deleting by remember { mutableStateOf<CloneSpec?>(null) }
    var clearing by remember { mutableStateOf(false) }
    var statusFilter by remember { mutableStateOf("all") }
    var query by remember { mutableStateOf("") }

    fun stateOf(spec: CloneSpec): String =
        snapshots[spec.id]?.state ?: if (spec.enabled) "stopped" else "disabled"

    val healthyCount = state.clones.count { stateOf(it) == "healthy" }
    val degradedCount = state.clones.count {
        val status = stateOf(it)
        status == "degraded" || status == "reconnecting" || status == "connecting"
    }
    val quarantinedCount = state.clones.count { stateOf(it) == "quarantined" }

    val filteredClones = remember(state.clones, snapshots, statusFilter, query) {
        val needle = query.trim()
        state.clones.filter { spec ->
            val status = snapshots[spec.id]?.state ?: if (spec.enabled) "stopped" else "disabled"
            val matchesStatus = when (statusFilter) {
                "healthy" -> status == "healthy"
                "degraded" -> status == "degraded" || status == "reconnecting" || status == "connecting"
                "quarantined" -> status == "quarantined"
                else -> true
            }
            val matchesQuery = needle.isEmpty() || spec.name.contains(needle, ignoreCase = true)
            matchesStatus && matchesQuery
        }
    }

    val badgeColor = when {
        state.clones.isEmpty() -> p.muted
        healthyCount == state.clones.size -> p.green
        else -> p.amber
    }
    val badgeBg = when {
        state.clones.isEmpty() -> p.surface2
        healthyCount == state.clones.size -> p.greenSoft
        else -> p.amberSoft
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
                title = "Clones",
                subtitle = "Worker fleet & adaptive flow balancer",
                trailing = {
                    Chip(
                        "$healthyCount/${state.clones.size} healthy",
                        color = badgeColor,
                        background = badgeBg,
                        dot = true,
                    )
                },
            )
        }

        item {
            AppCard {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Eyebrow("Clone Load Balancer", modifier = Modifier.weight(1f))
                    AppLink("Tune", { onNavigate(Routes.SETTINGS) })
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SelectField(
                        value = strategy.wire,
                        options = Strategy.entries.map { it.wire to it.label.substringBefore(" (") },
                        onSelect = { vm.setStrategy(Strategy.fromWire(it)) },
                        modifier = Modifier.weight(1f),
                    )
                    SelectField(
                        value = profile.wire,
                        options = BalancerProfile.entries.map { it.wire to it.label.substringBefore(" network") },
                        onSelect = { vm.setBalancerProfile(BalancerProfile.fromWire(it)) },
                        modifier = Modifier.weight(1f),
                    )
                }
                Text(
                    strategy.description,
                    color = p.muted,
                    fontSize = 11.sp,
                    lineHeight = 15.sp,
                )
                Note(
                    "Last decision: ${balancer.picked.ifBlank { "none yet" }} · " +
                        "${balancer.candidates} eligible" +
                        if (balancer.reason.isNotBlank()) " · ${balancer.reason}" else "",
                )
            }
        }

        item {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    PillButton(
                        text = "Spawn",
                        onClick = { showAdd = true },
                        kind = PillKind.PRIMARY,
                        icon = Icons.Filled.Add,
                        modifier = Modifier.weight(1f),
                        height = 38.dp,
                    )
                    PillButton(
                        text = "Ping all",
                        onClick = { vm.runPing(state.settings.keepAliveTarget) },
                        kind = PillKind.SECONDARY,
                        icon = Icons.Filled.NetworkCheck,
                        modifier = Modifier.weight(1f),
                        height = 38.dp,
                        enabled = !pinging,
                    )
                    CircleIconButton(
                        icon = Icons.Filled.DeleteSweep,
                        contentDescription = "Clear / delete clones",
                        onClick = { clearing = true },
                        size = 38.dp,
                        background = if (state.clones.isNotEmpty()) p.redSoft else p.surface2,
                        tint = if (state.clones.isNotEmpty()) p.red else p.faint,
                        enabled = state.clones.isNotEmpty(),
                    )
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    CompactTextField(
                        value = query,
                        onValueChange = { query = it },
                        placeholder = "Search clones…",
                        modifier = Modifier.weight(1f),
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            "Quick add",
                            color = p.muted,
                            fontSize = 10.5.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                        listOf(1, 3, 5).forEach { count ->
                            PillButton(
                                text = "+$count",
                                onClick = { vm.addClonesFromActive(count) },
                                kind = PillKind.SECONDARY,
                                compact = true,
                                height = 32.dp,
                            )
                        }
                    }
                }
            }
        }

        item {
            ChipRow(
                items = listOf(
                    "all" to "All (${state.clones.size})",
                    "healthy" to "Healthy ($healthyCount)",
                    "degraded" to "Degraded ($degradedCount)",
                    "quarantined" to "Quarantined ($quarantinedCount)",
                ),
                selected = statusFilter,
                onSelect = { statusFilter = it },
            )
        }

        if (state.clones.isEmpty()) {
            item {
                AppCard {
                    EmptyState(
                        icon = Icons.Filled.Add,
                        title = "No clones yet",
                        text = "Select a profile and spawn one or more isolated clones.",
                        actionLabel = if (state.profiles.isEmpty()) "Create a profile first" else "Spawn clones",
                        onAction = {
                            if (state.profiles.isNotEmpty()) showAdd = true else onNavigate(Routes.PROFILES)
                        },
                    )
                }
            }
        } else {
            if (filteredClones.isEmpty()) {
                item {
                    AppCard {
                        EmptyState(
                            icon = Icons.Filled.NetworkCheck,
                            title = "No matching clones",
                            text = "Try another health filter or clear the search, or spawn a clone from the active profile.",
                            actionLabel = "Show all",
                            onAction = {
                                statusFilter = "all"
                                query = ""
                            },
                        )
                    }
                }
            }
            items(filteredClones, key = { it.id }) { spec ->
                val snapshot = snapshots[spec.id]
                val info = resolved[spec.id]
                CloneCard(
                    spec = spec,
                    snapshot = snapshot,
                    profileName = info?.profile?.name ?: "missing profile",
                    domain = info?.domain.orEmpty(),
                    resolverNames = info?.resolvers
                        ?.takeIf { it.isNotEmpty() }
                        ?.let { resolvers ->
                            resolvers.joinToString(", ") { it.name.ifBlank { it.address } }
                        }
                        .orEmpty(),
                    onToggle = { vm.setCloneEnabled(spec.id, it) },
                    onEdit = { editing = spec },
                    onDelete = { deleting = spec },
                    onDuplicate = { vm.duplicateClone(spec.id) },
                    onRecover = { vm.recoverClone(spec.id) },
                    onPing = { vm.runPing(state.settings.keepAliveTarget, spec.id) },
                    pinging = pinging,
                )
            }
        }
    }

    if (clearing) {
        ClearClonesDialog(
            clones = state.clones,
            profiles = state.profiles,
            onDismiss = { clearing = false },
            onConfirm = { profileId ->
                vm.deleteClonesForProfile(profileId)
                clearing = false
            },
        )
    }

    if (showAdd) {
        AddCloneDialog(
            profiles = state.profiles,
            defaultProfileId = state.activeProfileId,
            onDismiss = { showAdd = false },
            onAdd = { profileId, count ->
                vm.addClones(profileId, count)
                showAdd = false
            },
        )
    }
    editing?.let { spec ->
        CloneDialog(
            initial = spec,
            profiles = state.profiles,
            resolvers = state.resolvers,
            onDismiss = { editing = null },
            onSave = {
                vm.updateClone(it)
                editing = null
            },
        )
    }
    deleting?.let { spec ->
        ConfirmDialog(
            title = "Delete clone?",
            text = "“${spec.name}” will be torn down. Other clones and their active sessions are not affected.",
            confirmLabel = "Delete",
            onConfirm = { vm.deleteClone(spec.id) },
            onDismiss = { deleting = null },
        )
    }
}

@Composable
private fun CloneCard(
    spec: CloneSpec,
    snapshot: CloneSnapshot?,
    profileName: String,
    domain: String,
    resolverNames: String,
    onToggle: (Boolean) -> Unit,
    onEdit: () -> Unit,
    onDelete: () -> Unit,
    onDuplicate: () -> Unit,
    onRecover: () -> Unit,
    onPing: () -> Unit,
    pinging: Boolean,
) {
    val p = LocalPalette.current
    val state = snapshot?.state ?: if (spec.enabled) "stopped" else "disabled"
    CloneCardSurface(
        title = spec.name,
        subtitle = "$profileName · ${domain.ifBlank { "no domain" }}",
        status = state,
        modifier = Modifier.alpha(if (spec.enabled) 1f else 0.66f),
        headerActions = {
            StateChip(state)
            Spacer(Modifier.width(6.dp))
            AppSwitch(checked = spec.enabled, onCheckedChange = onToggle)
        },
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            StatTile("RTT", formatRtt(snapshot?.latencyMs ?: 0), Modifier.weight(1f))
            StatTile(
                "Conns",
                "${snapshot?.activeConns ?: 0}/${snapshot?.totalConns ?: 0}",
                Modifier.weight(1f),
            )
            StatTile("Uptime", formatDuration(snapshot?.uptimeMs ?: 0), Modifier.weight(1f))
        }
        Text(
            "score ${snapshot?.score ?: 0} · fail streak ${snapshot?.failureStreak ?: 0} · " +
                "soft ${snapshot?.softFailures ?: 0} · prio ${spec.priority} · w${spec.weight}",
            color = p.muted,
            fontSize = 10.5.sp,
            lineHeight = 14.sp,
        )
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                "TX ${formatBytes(snapshot?.txBytes ?: 0)} · RX ${formatBytes(snapshot?.rxBytes ?: 0)}",
                color = p.text,
                fontSize = 11.5.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                formatRate((snapshot?.txBps ?: 0.0) + (snapshot?.rxBps ?: 0.0)),
                color = p.accentHi,
                fontSize = 11.5.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
            )
        }
        if (resolverNames.isNotBlank()) {
            Text(
                "Pool candidates: $resolverNames",
                color = p.muted,
                fontSize = 10.5.sp,
                lineHeight = 14.sp,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Text(
            "Pool contribution: ${snapshot?.poolQueries ?: 0} queries · capacity usage " +
                String.format(
                    Locale.US,
                    "%.0f%%",
                    (snapshot?.poolCapacityUsage ?: 0.0) * 100.0,
                ),
            color = p.accentHi,
            fontSize = 10.5.sp,
            fontWeight = FontWeight.SemiBold,
        )
        val lastError = snapshot?.lastError.orEmpty()
        if (lastError.isNotBlank()) {
            Note(lastError, warn = true)
        }
        HorizontalDivider(color = p.border)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                "${spec.resolverIds.size} ${if (spec.resolverIds.size == 1) "resolver" else "resolvers"} in pool",
                color = p.muted,
                fontSize = 11.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
            CircleIconButton(
                icon = Icons.Filled.Edit,
                contentDescription = "Edit",
                onClick = onEdit,
                size = 34.dp,
                background = p.surface2,
                tint = p.text,
            )
            Spacer(Modifier.width(6.dp))
            CircleIconButton(
                icon = Icons.Filled.ContentCopy,
                contentDescription = "Duplicate",
                onClick = onDuplicate,
                size = 34.dp,
                background = p.surface2,
                tint = p.text,
            )
            Spacer(Modifier.width(6.dp))
            CircleIconButton(
                icon = Icons.Filled.Delete,
                contentDescription = "Delete",
                onClick = onDelete,
                size = 34.dp,
                background = p.redSoft,
                tint = p.red,
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PillButton(
                text = "Ping clone",
                onClick = onPing,
                kind = PillKind.SECONDARY,
                icon = Icons.Filled.NetworkCheck,
                modifier = Modifier.weight(1f),
                compact = true,
                height = 34.dp,
                enabled = !pinging,
            )
            PillButton(
                text = "Recover",
                onClick = onRecover,
                kind = PillKind.GHOST,
                icon = Icons.Filled.Refresh,
                modifier = Modifier.weight(1f),
                compact = true,
                height = 34.dp,
            )
        }
    }
}

@Composable
private fun ClearClonesDialog(
    clones: List<CloneSpec>,
    profiles: List<Profile>,
    onDismiss: () -> Unit,
    onConfirm: (profileId: String?) -> Unit,
) {
    var filter by remember { mutableStateOf<String?>(null) }
    val countsByProfile = clones.groupingBy { it.profileId }.eachCount()
    val affected = clones.count { filter == null || it.profileId == filter }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Delete clones") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    "Choose which clones to remove. Active sessions of removed clones are torn down; " +
                        "profiles, resolvers and settings are kept.",
                    fontSize = 12.sp,
                )
                FilterChip(
                    selected = filter == null,
                    onClick = { filter = null },
                    label = { Text("All clones (${clones.size})") },
                    modifier = Modifier.fillMaxWidth(),
                )
                profiles.forEach { profile ->
                    val count = countsByProfile[profile.id] ?: 0
                    if (count > 0) {
                        FilterChip(
                            selected = filter == profile.id,
                            onClick = { filter = profile.id },
                            label = { Text("${profile.name} ($count)") },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
                Text(
                    "$affected clone(s) will be removed.",
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        },
        confirmButton = {
            Button(
                enabled = affected > 0,
                onClick = { onConfirm(filter) },
            ) { Text("Delete") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    )
}
