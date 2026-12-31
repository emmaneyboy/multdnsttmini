package com.emmaneyboy.multdnstt.ui.screens

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.AppCard
import com.emmaneyboy.multdnstt.ui.components.AppSwitch
import com.emmaneyboy.multdnstt.ui.components.Chip
import com.emmaneyboy.multdnstt.ui.components.ChoiceChips
import com.emmaneyboy.multdnstt.ui.components.CompactTextField
import com.emmaneyboy.multdnstt.ui.components.Dot
import com.emmaneyboy.multdnstt.ui.components.ErrorState
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.LabeledField
import com.emmaneyboy.multdnstt.ui.components.Note
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.components.QrCodeImage
import com.emmaneyboy.multdnstt.ui.components.SegmentedControl
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.HotshareUrl
import com.emmaneyboy.multdnstt.vpn.VpnState
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning

@Composable
fun HotshareScreen(vm: MainViewModel, onConnectLink: (String) -> Unit) {
    val p = LocalPalette.current
    val state by vm.state.collectAsStateWithLifecycle()
    val vpnState by vm.vpnState.collectAsStateWithLifecycle()
    val telemetry by vm.telemetry.collectAsStateWithLifecycle()
    val hotshareAddress by vm.hotshareAddress.collectAsStateWithLifecycle()
    val settings = state.settings
    val snapshot = telemetry.engine
    val connected = vpnState is VpnState.Connected
    val scanContext = LocalContext.current

    var page by rememberSaveable { mutableStateOf("host") }
    var joinLink by rememberSaveable { mutableStateOf("") }
    // Keyed without "enabled" so the switch does not discard unsaved edits.
    var shareDraft by remember(settings.share.copy(enabled = false)) { mutableStateOf(settings.share) }
    val shareDirty = shareDraft.copy(enabled = settings.share.enabled) != settings.share

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp),
        contentPadding = PaddingValues(top = 14.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            PageHeader(
                title = "Share",
                subtitle = "Hotspot proxy & join a share",
            )
        }

        item {
            SegmentedControl(
                options = listOf("host" to "Share device", "join" to "Join a share"),
                selected = page,
                onSelect = { page = it },
            )
        }

        if (page == "host") {
            item {
                AppCard {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                "Wi-Fi / Hotspot Sharing",
                                color = p.text,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Bold,
                            )
                            Text(
                                "Expose SOCKS5 & HTTP bridge on LAN",
                                color = p.muted,
                                fontSize = 11.5.sp,
                            )
                        }
                        AppSwitch(
                            checked = settings.share.enabled,
                            onCheckedChange = { vm.setHotshareEnabled(it) },
                        )
                    }

                    val statusColor = when {
                        settings.share.enabled && connected -> p.green
                        settings.share.enabled -> p.amber
                        else -> p.muted
                    }
                    val statusBg = when {
                        settings.share.enabled && connected -> p.greenSoft
                        settings.share.enabled -> p.amberSoft
                        else -> p.surface2
                    }
                    val statusTitle = when {
                        !settings.share.enabled -> "Hotshare is off"
                        connected -> "Hotshare is active"
                        else -> "Waiting for VPN connection"
                    }
                    val statusSub = if (settings.share.httpEnabled) {
                        "SOCKS5 and HTTP proxy enabled"
                    } else {
                        "SOCKS5 proxy enabled"
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .background(p.surface2, RoundedCornerShape(12.dp))
                            .border(1.dp, p.border, RoundedCornerShape(12.dp))
                            .padding(horizontal = 11.dp, vertical = 9.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Dot(statusColor, size = 7.dp)
                        Column(Modifier.weight(1f)) {
                            Text(
                                statusTitle,
                                color = p.text,
                                fontSize = 12.5.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                statusSub,
                                color = p.muted,
                                fontSize = 10.5.sp,
                            )
                        }
                        Chip(
                            if (settings.share.enabled && connected) "Active" else if (settings.share.enabled) "Waiting" else "Off",
                            color = if (settings.share.enabled) statusColor else p.muted,
                            background = statusBg,
                        )
                    }

                    if (settings.share.enabled && !connected) {
                        Note("Sharing starts as soon as the VPN is connected.")
                    }
                    if (snapshot.share.lastError.isNotBlank()) {
                        ErrorState(
                            title = "Hotshare listener error",
                            text = snapshot.share.lastError,
                            actionLabel = "Retry",
                            onAction = { vm.applyShareSettings(settings.share) },
                        )
                    }

                    HorizontalDivider(color = p.border)

                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                "Also share HTTP proxy (same port)",
                                color = p.text,
                                fontSize = 12.5.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                "Accepts http:// proxy clients and HTTPS CONNECT on the same shared port with the same optional auth. UDP relay remains SOCKS5-only.",
                                color = p.muted,
                                fontSize = 11.sp,
                                lineHeight = 15.sp,
                            )
                        }
                        AppSwitch(
                            checked = shareDraft.httpEnabled,
                            onCheckedChange = { shareDraft = shareDraft.copy(httpEnabled = it) },
                        )
                    }

                    Eyebrow("Authentication")
                    ChoiceChips(
                        options = listOf("none" to "No auth", "userpass" to "Username & password"),
                        selected = shareDraft.authMode,
                        onSelect = { shareDraft = shareDraft.copy(authMode = it) },
                    )
                    if (shareDraft.authMode == "userpass") {
                        LabeledField(
                            "Username",
                            shareDraft.username,
                            { shareDraft = shareDraft.copy(username = it) },
                        )
                        LabeledField(
                            "Password",
                            shareDraft.password,
                            { shareDraft = shareDraft.copy(password = it) },
                            isSecret = true,
                        )
                    }

                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        PillButton(
                            text = "Apply Hotshare",
                            onClick = {
                                vm.applyShareSettings(
                                    shareDraft.copy(enabled = settings.share.enabled),
                                )
                            },
                            kind = PillKind.PRIMARY,
                            enabled = shareDirty,
                            modifier = Modifier.weight(1f),
                            height = 40.dp,
                        )
                        PillButton(
                            text = "Discard",
                            onClick = {
                                shareDraft = settings.share
                                vm.notifyActionCompleted("Unsaved Hotshare settings discarded")
                            },
                            kind = PillKind.SECONDARY,
                            enabled = shareDirty,
                            modifier = Modifier.weight(1f),
                            height = 40.dp,
                        )
                    }
                }
            }

            item {
                val authOff = settings.share.authMode == "none"
                Note(
                    if (authOff) {
                        "Authentication is off. Anyone on your hotspot or Wi-Fi can route traffic through " +
                            "this device while sharing is enabled."
                    } else {
                        "Authentication is on. Credentials travel inside the share URL/QR, so only send " +
                            "it to people you trust."
                    },
                    warn = authOff,
                )
            }

            if (connected && settings.share.enabled) {
                item {
                    AppCard {
                        Eyebrow("Connect another device")
                        val address = hotshareAddress
                        if (address == null) {
                            Text(
                                "Waiting for a usable Wi-Fi or hotspot IPv4 address…",
                                color = p.muted,
                                fontSize = 11.5.sp,
                                lineHeight = 16.sp,
                            )
                        } else {
                            val port = snapshot.share.port.takeIf { it in 1..65535 }
                                ?: settings.socksPort
                            val socksUrl = HotshareUrl.build(
                                ip = address.ip,
                                port = port,
                                authMode = settings.share.authMode,
                                username = settings.share.username,
                                password = settings.share.password,
                            )
                            val httpUrl = if (settings.share.httpEnabled) {
                                HotshareUrl.build(
                                    ip = address.ip,
                                    port = port,
                                    authMode = settings.share.authMode,
                                    username = settings.share.username,
                                    password = settings.share.password,
                                    scheme = "http",
                                )
                            } else {
                                null
                            }
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(7.dp),
                            ) {
                                Dot(p.green, size = 6.dp)
                                Text(
                                    "${address.interfaceName} · ${address.ip}" +
                                        if (address.hotspot) " · hotspot" else " · Wi-Fi/LAN",
                                    color = p.text,
                                    fontSize = 11.5.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    modifier = Modifier.weight(1f),
                                )
                            }
                            // One endpoint at a time: tabs switch between SOCKS5 and
                            // HTTP so the card keeps a single, compact layout.
                            val endpoints = buildList {
                                add("SOCKS5" to socksUrl)
                                httpUrl?.let { add("HTTP" to it) }
                            }
                            var selectedTab by rememberSaveable { mutableStateOf(0) }
                            val tab = selectedTab.coerceIn(0, endpoints.lastIndex)
                            if (endpoints.size > 1) {
                                SegmentedControl(
                                    options = endpoints.mapIndexed { index, pair -> index.toString() to pair.first },
                                    selected = tab.toString(),
                                    onSelect = { selectedTab = it.toIntOrNull() ?: 0 },
                                )
                            }
                            HotshareEndpoint(
                                vm = vm,
                                title = "${endpoints[tab].first} proxy",
                                url = endpoints[tab].second,
                                caption = "${endpoints[tab].first} · ${address.ip}:$port",
                            )
                            Note(
                                "Bandwidth warning: every shared connection uses this phone's tunnel and " +
                                    "mobile/Wi-Fi link. HTTP mode carries HTTP/HTTPS (CONNECT) TCP traffic " +
                                    "only; use SOCKS5 for UDP. Use auth on untrusted networks and disable " +
                                    "Hotshare when finished.",
                                warn = true,
                            )
                        }
                    }
                }
            }
        } else {
            item {
                AppCard {
                    Text(
                        "Join a remote share",
                        color = p.text,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        "Paste a socks5://[user:pass@]host:port link. Join mode routes all IPv4 traffic " +
                            "through Android VpnService TUN.",
                        color = p.muted,
                        fontSize = 11.5.sp,
                        lineHeight = 16.sp,
                    )
                    if (vpnState.isActive) {
                        Note(
                            "Disconnect the current session before joining another share.",
                            warn = true,
                        )
                    }
                    CompactTextField(
                        value = joinLink,
                        onValueChange = { joinLink = it },
                        placeholder = "socks5://192.168.43.1:10808",
                        mono = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        PillButton(
                            text = "Scan QR",
                            onClick = {
                                val options = GmsBarcodeScannerOptions.Builder()
                                    .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
                                    .build()
                                GmsBarcodeScanning.getClient(scanContext, options)
                                    .startScan()
                                    .addOnSuccessListener { code ->
                                        val value = code.rawValue.orEmpty().trim()
                                        if (value.isNotEmpty()) {
                                            joinLink = value
                                            // Connect straight away: scanning is the whole setup.
                                            onConnectLink(value)
                                        }
                                    }
                                    .addOnFailureListener {
                                        Toast.makeText(
                                            scanContext,
                                            "Scanner unavailable: ${it.message ?: "try again"}",
                                            Toast.LENGTH_LONG,
                                        ).show()
                                    }
                            },
                            kind = PillKind.SECONDARY,
                            icon = Icons.Filled.QrCodeScanner,
                            enabled = !vpnState.isActive,
                            modifier = Modifier.weight(1f),
                            height = 40.dp,
                        )
                        PillButton(
                            text = "Connect via link",
                            onClick = { onConnectLink(joinLink) },
                            kind = PillKind.PRIMARY,
                            icon = Icons.Filled.Link,
                            enabled = !vpnState.isActive && joinLink.isNotBlank(),
                            modifier = Modifier.weight(1f),
                            height = 40.dp,
                        )
                    }
                }
            }
            item {
                Note(
                    "Scanning a QR connects immediately. Links and credentials are held in memory only " +
                        "and are never saved to your profiles.",
                )
            }
            item {
                AppCard {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Eyebrow("Share from another device", modifier = Modifier.weight(1f))
                        Chip("How it works", color = p.accentHi, background = p.accentSoft)
                    }
                    Text(
                        "On the host phone, open Share → Share device, enable Hotshare while connected, " +
                            "then share the QR or copy the link. On this phone, connect via that link or scan " +
                            "the QR to route all IPv4 traffic through the remote Hotshare.",
                        color = p.muted,
                        fontSize = 11.5.sp,
                        lineHeight = 16.sp,
                    )
                }
            }
        }
    }
}

@Composable
private fun HotshareEndpoint(
    vm: MainViewModel,
    title: String,
    url: String,
    caption: String,
) {
    val p = LocalPalette.current
    val context = LocalContext.current
    Column(verticalArrangement = Arrangement.spacedBy(9.dp)) {
        Eyebrow(title)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(p.surface2, RoundedCornerShape(10.dp))
                .border(1.dp, p.border, RoundedCornerShape(10.dp))
                .padding(horizontal = 10.dp, vertical = 9.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            SelectionContainer(modifier = Modifier.weight(1f)) {
                Text(
                    url,
                    color = p.text,
                    fontSize = 11.sp,
                    lineHeight = 15.sp,
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.Medium,
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PillButton(
                text = "Copy URL",
                onClick = {
                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                    if (clipboard != null) {
                        clipboard.setPrimaryClip(ClipData.newPlainText(title, url))
                        vm.notifyActionCompleted("$title URL copied")
                    }
                },
                kind = PillKind.SECONDARY,
                icon = Icons.Filled.ContentCopy,
                modifier = Modifier.weight(1f),
                compact = true,
                height = 36.dp,
            )
            PillButton(
                text = "Share URL",
                onClick = {
                    val share = Intent(Intent.ACTION_SEND).apply {
                        type = "text/plain"
                        putExtra(Intent.EXTRA_TEXT, url)
                    }
                    runCatching {
                        context.startActivity(Intent.createChooser(share, "Share $title URL"))
                    }
                },
                kind = PillKind.PRIMARY,
                icon = Icons.Filled.Share,
                modifier = Modifier.weight(1f),
                compact = true,
                height = 36.dp,
            )
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .background(Color.White, RoundedCornerShape(14.dp))
                .padding(14.dp),
            contentAlignment = Alignment.Center,
        ) {
            QrCodeImage(url = url, modifier = Modifier.size(208.dp))
        }
        Text(
            caption,
            color = p.muted,
            fontSize = 10.5.sp,
            fontWeight = FontWeight.SemiBold,
            fontFamily = FontFamily.Monospace,
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 1.dp),
        )
    }
}
