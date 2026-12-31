package com.emmaneyboy.multdnstt.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Article
import androidx.compose.material.icons.filled.CallSplit
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.MonitorHeart
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.Note
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.navigation.Routes
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette

private data class MoreEntry(
    val icon: ImageVector,
    val title: String,
    val subtitle: String,
    val route: String,
)

@Composable
fun MoreScreen(onNavigate: (String) -> Unit) {
    val p = LocalPalette.current
    val sections = listOf(
        "Sharing & network" to listOf(
            MoreEntry(
                icon = Icons.Filled.Share,
                title = "Share & Join",
                subtitle = "Hotshare proxy, QR share or join a remote link",
                route = Routes.HOTSHARE,
            ),
            MoreEntry(
                icon = Icons.Filled.CallSplit,
                title = "Split tunneling",
                subtitle = "All apps, bypass list or allow list",
                route = Routes.SPLIT,
            ),
        ),
        "Diagnostics" to listOf(
            MoreEntry(
                icon = Icons.Filled.MonitorHeart,
                title = "Monitor & diagnostics",
                subtitle = "Balancer, resolver pool, UDP gateway and reachability",
                route = Routes.DIAGNOSTICS,
            ),
            MoreEntry(
                icon = Icons.Filled.Article,
                title = "Logs",
                subtitle = "Filter, pause, copy and export",
                route = Routes.LOGS,
            ),
        ),
        "App" to listOf(
            MoreEntry(
                icon = Icons.Filled.Settings,
                title = "Settings",
                subtitle = "Tunnel, strategy, buffers, battery and about",
                route = Routes.SETTINGS,
            ),
        ),
    )

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(top = 14.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item {
            PageHeader(
                title = "More",
                subtitle = "Network controls, diagnostics & preferences",
            )
        }

        sections.forEach { (title, entries) ->
            item {
                Column(verticalArrangement = Arrangement.spacedBy(7.dp)) {
                    Eyebrow(title, modifier = Modifier.padding(start = 2.dp))
                    val shape = RoundedCornerShape(16.dp)
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .background(p.surface, shape)
                            .border(1.dp, p.border, shape),
                    ) {
                        entries.forEachIndexed { index, entry ->
                            if (index > 0) {
                                HorizontalDivider(
                                    modifier = Modifier.padding(start = 60.dp),
                                    color = p.border,
                                )
                            }
                            MoreRow(entry = entry, onClick = { onNavigate(entry.route) })
                        }
                    }
                }
            }
        }

        item {
            Note(
                "Profiles, resolvers and clones stay on this device. Sharing exposes the tunnel to other " +
                    "devices on the same network while connected — enable auth on untrusted networks.",
            )
        }
    }
}

@Composable
private fun MoreRow(entry: MoreEntry, onClick: () -> Unit) {
    val p = LocalPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 62.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            modifier = Modifier
                .size(36.dp)
                .background(p.accentSoft, RoundedCornerShape(11.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                entry.icon,
                contentDescription = null,
                tint = p.accentHi,
                modifier = Modifier.size(18.dp),
            )
        }
        Column(Modifier.weight(1f)) {
            Text(
                entry.title,
                color = p.text,
                fontSize = 13.5.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.size(1.dp))
            Text(
                entry.subtitle,
                color = p.muted,
                fontSize = 11.5.sp,
                lineHeight = 15.sp,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Icon(
            Icons.Filled.ChevronRight,
            contentDescription = null,
            tint = p.faint,
            modifier = Modifier.size(18.dp),
        )
    }
}
