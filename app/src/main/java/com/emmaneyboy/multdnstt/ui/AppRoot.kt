package com.emmaneyboy.multdnstt.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Dashboard
import androidx.compose.material.icons.filled.DarkMode
import androidx.compose.material.icons.filled.Dns
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.LightMode
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.Person
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import com.emmaneyboy.multdnstt.data.model.ThemeMode
import com.emmaneyboy.multdnstt.ui.components.CircleIconButton
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.navigation.Routes
import com.emmaneyboy.multdnstt.ui.screens.ClonesScreen
import com.emmaneyboy.multdnstt.ui.screens.DashboardScreen
import com.emmaneyboy.multdnstt.ui.screens.DiagnosticsScreen
import com.emmaneyboy.multdnstt.ui.screens.HotshareScreen
import com.emmaneyboy.multdnstt.ui.screens.LogsScreen
import com.emmaneyboy.multdnstt.ui.screens.MoreScreen
import com.emmaneyboy.multdnstt.ui.screens.ProfilesScreen
import com.emmaneyboy.multdnstt.ui.screens.ResolversScreen
import com.emmaneyboy.multdnstt.ui.screens.SettingsScreen
import com.emmaneyboy.multdnstt.ui.screens.SplitTunnelScreen
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.vpn.VpnState

private data class BottomItem(val route: String, val label: String, val icon: ImageVector)

@Composable
fun AppRoot(
    vm: MainViewModel,
    onToggleVpn: () -> Unit,
    onConnectLink: (String) -> Unit,
    onMinimize: () -> Unit,
    onQuit: () -> Unit,
) {
    val navController = rememberNavController()
    val backStack by navController.currentBackStackEntryAsState()
    val route = backStack?.destination?.route
    val vpnState by vm.vpnState.collectAsStateWithLifecycle()
    val state by vm.state.collectAsStateWithLifecycle()
    val telemetry by vm.telemetry.collectAsStateWithLifecycle()
    val snackbarHostState = remember { SnackbarHostState() }
    val topLevel = route == null || route in Routes.topLevel
    var showExitPrompt by remember { mutableStateOf(false) }
    val p = LocalPalette.current

    val systemDark = isSystemInDarkTheme()
    val dark = when (ThemeMode.fromWire(state.settings.themeMode)) {
        ThemeMode.DARK -> true
        ThemeMode.LIGHT -> false
        ThemeMode.SYSTEM -> systemDark
    }

    val statusText = when (val current = vpnState) {
        is VpnState.Connected ->
            "Connected · ${current.cloneCount} ${if (current.cloneCount == 1) "clone" else "clones"}"
        VpnState.Connecting -> "Connecting…"
        is VpnState.Error -> "Error · tap Connect to retry"
        else -> "Offline · tap Connect"
    }
    val statusColor = when (vpnState) {
        is VpnState.Connected -> p.green
        VpnState.Connecting -> p.amber
        is VpnState.Error -> p.red
        else -> p.muted
    }

    // Hardware/system back on a top-level tab asks before leaving. Sub-screens
    // keep the normal back-to-previous navigation.
    BackHandler(enabled = topLevel && !showExitPrompt) { showExitPrompt = true }

    if (showExitPrompt) {
        AlertDialog(
            onDismissRequest = { showExitPrompt = false },
            title = { Text("Leave MultDnstt Mini?") },
            text = {
                Text(
                    "Minimize keeps the app and tunnel ready in the background. " +
                        "Quit closes the app; the VPN keeps running while connected.",
                )
            },
            confirmButton = {
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    TextButton(onClick = { showExitPrompt = false }) { Text("Stay") }
                    TextButton(onClick = {
                        showExitPrompt = false
                        onMinimize()
                    }) { Text("Minimize") }
                    TextButton(onClick = {
                        showExitPrompt = false
                        onQuit()
                    }) { Text("Quit") }
                }
            },
        )
    }

    LaunchedEffect(Unit) {
        vm.messages.collect { message -> snackbarHostState.showSnackbar(message) }
    }
    LaunchedEffect(vpnState) {
        val error = vpnState as? VpnState.Error
        if (error != null) snackbarHostState.showSnackbar(error.message)
    }

    val items = listOf(
        BottomItem(Routes.DASHBOARD, "Cockpit", Icons.Filled.Dashboard),
        BottomItem(Routes.CLONES, "Clones", Icons.Filled.Layers),
        BottomItem(Routes.RESOLVERS, "Resolvers", Icons.Filled.Dns),
        BottomItem(Routes.PROFILES, "Profiles", Icons.Filled.Person),
        BottomItem(Routes.MORE, "More", Icons.Filled.MoreHoriz),
    )
    val cloneBadge = telemetry.engine.total.takeIf { it > 0 }?.let { "${telemetry.engine.healthy}/$it" }
    val resolverBadge = telemetry.engine.smartPool.total.takeIf { it > 0 }
        ?.let { "${telemetry.engine.smartPool.active}/$it" }

    val navigate: (String) -> Unit = { destination -> navController.navigate(destination) }

    Scaffold(
        containerColor = p.bg,
        topBar = {
            TopBar(
                route = route,
                topLevel = topLevel,
                statusText = statusText,
                statusColor = statusColor,
                dark = dark,
                vpnActive = vpnState.isActive,
                onBack = { navController.popBackStack() },
                onToggleTheme = {
                    vm.setTheme(if (dark) ThemeMode.LIGHT else ThemeMode.DARK)
                },
                onToggleVpn = onToggleVpn,
            )
        },
        bottomBar = {
            if (topLevel) {
                BottomBar(
                    items = items,
                    route = route,
                    cloneBadge = cloneBadge,
                    resolverBadge = resolverBadge,
                    onSelect = { destination ->
                        navController.navigate(destination) {
                            popUpTo(navController.graph.findStartDestination().id) {
                                saveState = true
                            }
                            launchSingleTop = true
                            restoreState = true
                        }
                    },
                )
            }
        },
        snackbarHost = {
            SnackbarHost(snackbarHostState) { data ->
                Box(
                    modifier = Modifier
                        .padding(horizontal = 16.dp, vertical = 8.dp)
                        .fillMaxWidth()
                        .background(p.surface3, RoundedCornerShape(12.dp))
                        .border(1.dp, p.border2, RoundedCornerShape(12.dp))
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        data.visuals.message,
                        color = p.text,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        },
    ) { padding ->
        NavHost(
            navController = navController,
            startDestination = Routes.DASHBOARD,
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            composable(Routes.DASHBOARD) {
                DashboardScreen(
                    vm = vm,
                    onNavigate = navigate,
                    onToggleVpn = onToggleVpn,
                )
            }
            composable(Routes.HOTSHARE) {
                HotshareScreen(vm = vm, onConnectLink = onConnectLink)
            }
            composable(Routes.CLONES) {
                ClonesScreen(vm = vm, onNavigate = navigate)
            }
            composable(Routes.PROFILES) { ProfilesScreen(vm) }
            composable(Routes.RESOLVERS) {
                ResolversScreen(vm = vm, onNavigate = navigate)
            }
            composable(Routes.MORE) { MoreScreen(onNavigate = navigate) }
            composable(Routes.SPLIT) { SplitTunnelScreen(vm) }
            composable(Routes.DIAGNOSTICS) { DiagnosticsScreen(vm) }
            composable(Routes.SETTINGS) { SettingsScreen(vm) }
            composable(Routes.LOGS) { LogsScreen(vm) }
        }
    }
}

@Composable
private fun TopBar(
    route: String?,
    topLevel: Boolean,
    statusText: String,
    statusColor: Color,
    dark: Boolean,
    vpnActive: Boolean,
    onBack: () -> Unit,
    onToggleTheme: () -> Unit,
    onToggleVpn: () -> Unit,
) {
    val p = LocalPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(p.pane),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .statusBarsPadding()
                .height(58.dp)
                .padding(start = if (topLevel) 14.dp else 8.dp, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (topLevel) {
                Box(
                    modifier = Modifier
                        .size(30.dp)
                        .background(
                            Brush.linearGradient(listOf(p.accentHi, p.accent)),
                            RoundedCornerShape(9.dp),
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        "M",
                        color = Color.White,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.ExtraBold,
                    )
                }
                Column(Modifier.weight(1f)) {
                    Text(
                        "MultDnstt Mini",
                        color = p.text,
                        fontSize = 13.5.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        modifier = Modifier
                            .padding(top = 1.dp)
                            .background(p.surface2, RoundedCornerShape(20.dp))
                            .border(1.dp, p.border, RoundedCornerShape(20.dp))
                            .padding(horizontal = 7.dp, vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        Box(Modifier.size(6.dp).background(statusColor, CircleShape))
                        Text(
                            statusText,
                            color = statusColor,
                            fontSize = 10.5.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            } else {
                CircleIconButton(
                    icon = Icons.AutoMirrored.Filled.ArrowBack,
                    contentDescription = "Back",
                    onClick = onBack,
                    size = 36.dp,
                    background = p.surface,
                    tint = p.text,
                )
                Text(
                    Routes.title(route),
                    color = p.text,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(1f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            CircleIconButton(
                icon = if (dark) Icons.Filled.LightMode else Icons.Filled.DarkMode,
                contentDescription = "Toggle theme",
                onClick = onToggleTheme,
                size = 36.dp,
                background = p.surface,
                tint = p.text,
            )
            PillButton(
                text = if (vpnActive) "Disconnect" else "Connect",
                onClick = onToggleVpn,
                kind = if (vpnActive) PillKind.DANGER else PillKind.PRIMARY,
                height = 34.dp,
                compact = true,
            )
        }
        HorizontalDivider(color = p.border)
    }
}

@Composable
private fun BottomBar(
    items: List<BottomItem>,
    route: String?,
    cloneBadge: String?,
    resolverBadge: String?,
    onSelect: (String) -> Unit,
) {
    val p = LocalPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(p.pane)
            .navigationBarsPadding(),
    ) {
        HorizontalDivider(color = p.border)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(64.dp)
                .padding(horizontal = 4.dp, vertical = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            items.forEach { item ->
                val selected = route == item.route
                val badge = when (item.route) {
                    Routes.CLONES -> cloneBadge
                    Routes.RESOLVERS -> resolverBadge
                    else -> null
                }
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .clickable(role = Role.Tab) { onSelect(item.route) },
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    Box(contentAlignment = Alignment.TopEnd) {
                        Box(
                            modifier = Modifier
                                .width(52.dp)
                                .height(28.dp)
                                .background(
                                    if (selected) p.accentSoft else Color.Transparent,
                                    RoundedCornerShape(16.dp),
                                ),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                item.icon,
                                contentDescription = item.label,
                                tint = if (selected) p.accentHi else p.muted,
                                modifier = Modifier.size(19.dp),
                            )
                        }
                        if (!badge.isNullOrBlank()) {
                            Text(
                                badge,
                                color = if (selected) Color.White else p.text,
                                fontSize = 9.sp,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier
                                    .background(
                                        if (selected) p.accent else p.surface3,
                                        RoundedCornerShape(10.dp),
                                    )
                                    .border(
                                        1.dp,
                                        if (selected) Color.Transparent else p.border2,
                                        RoundedCornerShape(10.dp),
                                    )
                                    .padding(horizontal = 4.dp),
                            )
                        }
                    }
                    Spacer(Modifier.height(3.dp))
                    Text(
                        item.label,
                        color = if (selected) p.text else p.muted,
                        fontSize = 10.5.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}
