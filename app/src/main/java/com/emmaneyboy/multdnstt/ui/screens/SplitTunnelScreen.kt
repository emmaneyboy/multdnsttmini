package com.emmaneyboy.multdnstt.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CallSplit
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import com.emmaneyboy.multdnstt.data.model.SplitMode
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.AppCard
import com.emmaneyboy.multdnstt.ui.components.AppLink
import com.emmaneyboy.multdnstt.ui.components.AppSwitch
import com.emmaneyboy.multdnstt.ui.components.Chip
import com.emmaneyboy.multdnstt.ui.components.CompactTextField
import com.emmaneyboy.multdnstt.ui.components.EmptyState
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.LoadingState
import com.emmaneyboy.multdnstt.ui.components.Note
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.components.SegmentedControl
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.InstalledApp

@Composable
fun SplitTunnelScreen(vm: MainViewModel) {
    val p = LocalPalette.current
    val state by vm.state.collectAsStateWithLifecycle()
    val apps by vm.installedApps.collectAsStateWithLifecycle()
    val loading by vm.appsLoading.collectAsStateWithLifecycle()

    var query by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { vm.loadInstalledApps() }

    val mode = SplitMode.fromWire(state.settings.splitMode)
    val selected = when (mode) {
        SplitMode.ONLY -> state.settings.allowedPackages
        SplitMode.BYPASS -> state.settings.bypassPackages
        SplitMode.ALL -> emptyList()
    }.toSet()

    val filtered = remember(apps, query) {
        if (query.isBlank()) apps
        else apps.filter {
            it.label.contains(query, ignoreCase = true) ||
                it.packageName.contains(query, ignoreCase = true)
        }
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp),
        contentPadding = PaddingValues(top = 14.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item {
            PageHeader(
                title = "Split tunneling",
                subtitle = "All apps, bypass list or allow list",
                trailing = {
                    val selectedCount = when (mode) {
                        SplitMode.ALL -> 0
                        else -> selected.size
                    }
                    Chip(
                        when (mode) {
                            SplitMode.ALL -> "Off"
                            SplitMode.BYPASS -> "Bypass · $selectedCount"
                            SplitMode.ONLY -> "Only · $selectedCount"
                        },
                        color = if (mode == SplitMode.ALL) p.muted else p.accentHi,
                        background = if (mode == SplitMode.ALL) p.surface2 else p.accentSoft,
                        dot = mode != SplitMode.ALL,
                    )
                },
            )
        }

        item {
            AppCard {
                Eyebrow("Mode")
                SegmentedControl(
                    options = SplitMode.entries.map { option ->
                        option.wire to when (option) {
                            SplitMode.ALL -> "All apps"
                            SplitMode.BYPASS -> "Bypass"
                            SplitMode.ONLY -> "Only"
                        }
                    },
                    selected = mode.wire,
                    onSelect = { wire -> vm.setSplitMode(SplitMode.fromWire(wire)) },
                )
                Text(
                    when (mode) {
                        SplitMode.ALL -> "All apps are routed through the tunnel. MultDnstt Mini excludes itself automatically."
                        SplitMode.BYPASS -> "Selected apps bypass the VPN. MultDnstt Mini is always excluded to prevent routing loops."
                        SplitMode.ONLY -> "Only selected apps use the VPN. MultDnstt Mini itself is not routed by design."
                    },
                    color = p.muted,
                    fontSize = 11.5.sp,
                    lineHeight = 16.sp,
                )
                Text(
                    "Applies on the next connection or reconnect.",
                    color = p.faint,
                    fontSize = 10.5.sp,
                )
                if (mode != SplitMode.ALL) {
                    Chip(
                        "${selected.size} ${if (selected.size == 1) "app" else "apps"} selected",
                        color = p.accentHi,
                        background = p.accentSoft,
                    )
                }
            }
        }

        if (mode == SplitMode.ALL) {
            item {
                AppCard {
                    EmptyState(
                        icon = Icons.Filled.CallSplit,
                        title = "All apps are tunneled",
                        text = "Choose Bypass or Only to pick individual apps that should skip or use the VPN.",
                    )
                }
            }
        } else {
            item {
                AppCard {
                    CompactTextField(
                        value = query,
                        onValueChange = { query = it },
                        placeholder = "Search apps…",
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Text(
                            "${filtered.size} ${if (filtered.size == 1) "app" else "apps"}",
                            color = p.muted,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f),
                        )
                        AppLink(
                            "Select all",
                            {
                                if (filtered.isNotEmpty()) {
                                    vm.setSplitSelection(filtered.map { it.packageName }, true)
                                }
                            },
                        )
                        AppLink("Clear", { vm.setSplitSelection(filtered.map { it.packageName }, false) })
                    }
                    if (query.isNotBlank()) {
                        AppLink("Clear search", { query = "" }, color = p.muted)
                    }
                }
            }

            if (loading) {
                item {
                    LoadingState(
                        title = "Loading apps",
                        text = "Installed app names are being enumerated on this device.",
                    )
                }
            }

            if (!loading && filtered.isEmpty()) {
                item {
                    AppCard {
                        EmptyState(
                            icon = Icons.Filled.Search,
                            title = "No apps found",
                            text = "Clear the search or verify that installed apps are available.",
                            actionLabel = "Clear search",
                            onAction = { query = "" },
                        )
                    }
                }
            }

            items(filtered, key = { it.packageName }) { app ->
                AppRow(
                    app = app,
                    checked = app.packageName in selected,
                    enabled = true,
                    onToggle = { checked ->
                        vm.setSplitSelection(listOf(app.packageName), checked)
                    },
                )
            }
        }

        item {
            Note(
                "Split tunnelling uses VpnService.addAllowedApplication() / addDisallowedApplication(). " +
                    "Android requires QUERY_ALL_PACKAGES to enumerate apps; nothing leaves the device.",
            )
        }
    }
}

@Composable
private fun AppRow(
    app: InstalledApp,
    checked: Boolean,
    enabled: Boolean,
    onToggle: (Boolean) -> Unit,
) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(12.dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(p.surface, shape)
            .border(1.dp, if (checked) p.accentHi.copy(alpha = 0.45f) else p.border, shape)
            .clickable(enabled = enabled) { onToggle(!checked) }
            .padding(horizontal = 10.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        AppSwitch(
            checked = checked,
            onCheckedChange = onToggle,
            enabled = enabled,
        )
        Spacer(Modifier.width(2.dp))
        Column(Modifier.weight(1f)) {
            Text(
                app.label,
                color = p.text,
                fontSize = 12.5.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                app.packageName + if (app.system) " · system" else "",
                color = p.muted,
                fontSize = 10.5.sp,
                fontFamily = FontFamily.Monospace,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (checked) {
            Chip("On", color = p.accentHi, background = p.accentSoft)
        }
    }
}
