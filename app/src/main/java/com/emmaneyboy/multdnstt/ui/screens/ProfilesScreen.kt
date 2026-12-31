package com.emmaneyboy.multdnstt.ui.screens

import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Upload
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.data.model.Profile
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.AppCard
import com.emmaneyboy.multdnstt.ui.components.AppLink
import com.emmaneyboy.multdnstt.ui.components.Chip
import com.emmaneyboy.multdnstt.ui.components.CircleIconButton
import com.emmaneyboy.multdnstt.ui.components.ConfirmDialog
import com.emmaneyboy.multdnstt.ui.components.EmptyState
import com.emmaneyboy.multdnstt.ui.components.Eyebrow
import com.emmaneyboy.multdnstt.ui.components.Note
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.components.ProfileCard as ProfileCardSurface
import com.emmaneyboy.multdnstt.ui.components.SecretRow
import com.emmaneyboy.multdnstt.ui.dialogs.ImportDialog
import com.emmaneyboy.multdnstt.ui.dialogs.ProfileDialog
import com.emmaneyboy.multdnstt.ui.dialogs.ProfileExportDialog
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette

@Composable
fun ProfilesScreen(vm: MainViewModel) {
    val p = LocalPalette.current
    val state by vm.state.collectAsStateWithLifecycle()
    var editing by remember { mutableStateOf<Profile?>(null) }
    var creating by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf<Profile?>(null) }
    var revealing by remember { mutableStateOf<Set<String>>(emptySet()) }
    var showImport by remember { mutableStateOf(false) }
    var exporting by remember { mutableStateOf<List<Profile>?>(null) }
    var selecting by remember { mutableStateOf(false) }
    var selectedIds by remember { mutableStateOf<Set<String>>(emptySet()) }
    var confirmDeleteSelected by remember { mutableStateOf(false) }
    var confirmClearAll by remember { mutableStateOf(false) }
    var activePickerMenu by remember { mutableStateOf(false) }
    // Drop selections for profiles that no longer exist (deleted, imported over, etc.).
    val liveIds = state.profiles.map { it.id }.toSet()
    val selection = selectedIds.intersect(liveIds)
    val endSelection = {
        selecting = false
        selectedIds = emptySet()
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
                title = "Profiles",
                subtitle = "Reusable dnstt + SSH endpoints",
                trailing = {
                    PillButton(
                        text = "New",
                        onClick = { creating = true },
                        kind = PillKind.PRIMARY,
                        icon = Icons.Filled.Add,
                        compact = true,
                        height = 34.dp,
                    )
                },
            )
        }

        if (state.profiles.isNotEmpty() && !selecting) {
            val activeProfile = state.profiles.firstOrNull { it.id == state.activeProfileId }
                ?: state.profiles.firstOrNull()
            item {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Eyebrow("Active profile")
                    Box {
                        AppCard(
                            padding = 12.dp,
                            modifier = Modifier.clickable { activePickerMenu = true },
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Column(Modifier.weight(1f)) {
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        Text(
                                            activeProfile?.let { it.name.ifBlank { it.domain } } ?: "None",
                                            color = p.text,
                                            fontSize = 14.sp,
                                            fontWeight = FontWeight.Bold,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.weight(1f, fill = false),
                                        )
                                        if (activeProfile != null) {
                                            Chip("active", color = p.accentHi, background = p.accentSoft)
                                        }
                                    }
                                    Text(
                                        "${activeProfile?.domain?.ifBlank { "no domain" } ?: "—"} · " +
                                            "${state.clones.count { it.profileId == activeProfile?.id }} clones",
                                        color = p.muted,
                                        fontSize = 11.sp,
                                        fontFamily = FontFamily.Monospace,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                Icon(
                                    Icons.Filled.ArrowDropDown,
                                    contentDescription = null,
                                    tint = p.muted,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                        }
                        DropdownMenu(
                            expanded = activePickerMenu,
                            onDismissRequest = { activePickerMenu = false },
                        ) {
                            state.profiles.forEach { profile ->
                                DropdownMenuItem(
                                    text = {
                                        Text(
                                            profile.name.ifBlank { profile.domain },
                                            color = if (profile.id == state.activeProfileId) p.accentHi else p.text,
                                            fontSize = 12.5.sp,
                                        )
                                    },
                                    onClick = {
                                        activePickerMenu = false
                                        vm.setActiveProfile(profile.id)
                                    },
                                )
                            }
                        }
                    }
                }
            }
        }

        item {
            when {
                selecting && state.profiles.isNotEmpty() -> {
                    AppCard(padding = 10.dp) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            CircleIconButton(
                                icon = Icons.Filled.Close,
                                contentDescription = "Cancel selection",
                                onClick = endSelection,
                                size = 36.dp,
                                background = p.surface2,
                                tint = p.text,
                            )
                            Text(
                                "${selection.size} selected",
                                color = p.text,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier
                                    .weight(1f)
                                    .padding(start = 4.dp),
                            )
                            AppLink(
                                if (selection.size == state.profiles.size) "None" else "All",
                                {
                                    selectedIds = if (selection.size == state.profiles.size) {
                                        emptySet()
                                    } else {
                                        liveIds
                                    }
                                },
                            )
                            Spacer(Modifier.width(8.dp))
                            CircleIconButton(
                                icon = Icons.Filled.Share,
                                contentDescription = "Export selected",
                                onClick = { exporting = state.profiles.filter { it.id in selection } },
                                size = 34.dp,
                                background = p.surface2,
                                tint = if (selection.isNotEmpty()) p.text else p.faint,
                                enabled = selection.isNotEmpty(),
                            )
                            Spacer(Modifier.width(4.dp))
                            CircleIconButton(
                                icon = Icons.Filled.Delete,
                                contentDescription = "Delete selected",
                                onClick = { confirmDeleteSelected = true },
                                size = 34.dp,
                                background = p.redSoft,
                                tint = if (selection.isNotEmpty()) p.red else p.faint,
                                enabled = selection.isNotEmpty(),
                            )
                        }
                    }
                }

                state.profiles.isEmpty() -> {
                    PillButton(
                        text = "Import profiles",
                        onClick = { showImport = true },
                        kind = PillKind.SECONDARY,
                        icon = Icons.Filled.Upload,
                        modifier = Modifier.fillMaxWidth(),
                        height = 38.dp,
                    )
                }

                else -> {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "${state.profiles.size} ${if (state.profiles.size == 1) "profile" else "profiles"}",
                            color = p.muted,
                            fontSize = 11.5.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f),
                        )
                        AppLink("Import", { showImport = true })
                        Spacer(Modifier.width(12.dp))
                        AppLink("Export all", { exporting = state.profiles })
                        Spacer(Modifier.width(12.dp))
                        AppLink("Select", { selecting = true })
                        Spacer(Modifier.width(12.dp))
                        AppLink("Clear all", { confirmClearAll = true }, color = p.red)
                    }
                }
            }
        }

        if (state.profiles.isEmpty()) {
            item {
                AppCard {
                    EmptyState(
                        icon = Icons.Filled.Add,
                        title = "No profiles",
                        text = "Create a profile with the dnstt tunnel domain, public key and SSH login.",
                        actionLabel = "Create profile",
                        onAction = { creating = true },
                    )
                }
            }
        } else {
            items(state.profiles, key = { it.id }) { profile ->
                val revealed = profile.id in revealing
                val isSelected = profile.id in selection
                ProfileCardSurface(
                    title = profile.name,
                    domain = profile.domain,
                    cloneCount = state.clones.count { it.profileId == profile.id },
                    active = state.activeProfileId == profile.id,
                    selected = isSelected,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable(enabled = selecting) {
                            selectedIds = if (isSelected) selection - profile.id else selection + profile.id
                        },
                    leadingContent = {
                        if (selecting) {
                            Checkbox(
                                checked = isSelected,
                                onCheckedChange = {
                                    selectedIds = if (isSelected) {
                                        selection - profile.id
                                    } else {
                                        selection + profile.id
                                    }
                                },
                            )
                            Spacer(Modifier.width(4.dp))
                        }
                    },
                ) {
                    if (!selecting) {
                        SecretRow("Public key", profile.publicKey, revealed) {
                            revealing = if (revealed) revealing - profile.id else revealing + profile.id
                        }
                        Text(
                            "SSH ${profile.sshUser}@${profile.sshHost.ifBlank { "server" }}:${profile.sshPort}",
                            color = p.text,
                            fontSize = 11.5.sp,
                            fontFamily = FontFamily.Monospace,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (profile.sshPassword.isNotBlank()) {
                            SecretRow("SSH password", profile.sshPassword, revealed) {
                                revealing = if (revealed) revealing - profile.id else revealing + profile.id
                            }
                        }
                        if (profile.sshPrivateKey.isNotBlank()) {
                            SecretRow("Private key", profile.sshPrivateKey, revealed) {
                                revealing = if (revealed) revealing - profile.id else revealing + profile.id
                            }
                        }
                        if (profile.notes.isNotBlank()) {
                            Text(
                                profile.notes,
                                color = p.muted,
                                fontSize = 11.5.sp,
                                lineHeight = 16.sp,
                            )
                        }

                        val resolverNames = state.resolvers
                            .filter { it.id in profile.resolverIds }
                            .joinToString { it.name.ifBlank { it.address } }
                        Text(
                            if (resolverNames.isBlank()) {
                                "Default resolvers: all enabled"
                            } else {
                                "Resolvers: $resolverNames"
                            },
                            color = p.muted,
                            fontSize = 10.5.sp,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )

                        HorizontalDivider(color = p.border)
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                "Spawn clones",
                                color = p.muted,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.weight(1f),
                            )
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                listOf(1, 3, 5).forEach { count ->
                                    PillButton(
                                        text = "+$count",
                                        onClick = { vm.addClones(profile.id, count) },
                                        kind = PillKind.SECONDARY,
                                        compact = true,
                                        height = 30.dp,
                                    )
                                }
                            }
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            val isActive = state.activeProfileId == profile.id
                            PillButton(
                                text = if (isActive) "Active" else "Activate",
                                onClick = { vm.setActiveProfile(profile.id) },
                                kind = if (isActive) PillKind.GHOST else PillKind.PRIMARY,
                                enabled = !isActive,
                                compact = true,
                                height = 34.dp,
                            )
                            Spacer(Modifier.weight(1f))
                            CircleIconButton(
                                icon = Icons.Filled.Edit,
                                contentDescription = "Edit",
                                onClick = { editing = profile },
                                size = 34.dp,
                                background = p.surface2,
                                tint = p.text,
                            )
                            Spacer(Modifier.width(4.dp))
                            CircleIconButton(
                                icon = Icons.Filled.ContentCopy,
                                contentDescription = "Duplicate",
                                onClick = { vm.duplicateProfile(profile.id) },
                                size = 34.dp,
                                background = p.surface2,
                                tint = p.text,
                            )
                            Spacer(Modifier.width(4.dp))
                            CircleIconButton(
                                icon = Icons.Filled.Share,
                                contentDescription = "Export",
                                onClick = { exporting = listOf(profile) },
                                size = 34.dp,
                                background = p.surface2,
                                tint = p.text,
                            )
                            Spacer(Modifier.width(4.dp))
                            CircleIconButton(
                                icon = Icons.Filled.Delete,
                                contentDescription = "Delete",
                                onClick = { deleting = profile },
                                size = 34.dp,
                                background = p.redSoft,
                                tint = p.red,
                            )
                        }
                    }
                }
            }
            item {
                Note(
                    "Exports contain profile details only (no clones, resolvers or settings). " +
                        "Secrets stay on device until you share an export, so treat it as sensitive.",
                )
            }
        }
    }

    if (creating) {
        ProfileDialog(
            initial = null,
            resolvers = state.resolvers,
            onDismiss = { creating = false },
            onSave = {
                vm.saveProfile(it)
                creating = false
            },
        )
    }
    editing?.let { profile ->
        ProfileDialog(
            initial = profile,
            resolvers = state.resolvers,
            onDismiss = { editing = null },
            onSave = {
                vm.saveProfile(it)
                editing = null
            },
        )
    }
    deleting?.let { profile ->
        ConfirmDialog(
            title = "Delete profile?",
            text = "“${profile.name}” and every clone spawned from it will be removed. Other clones keep running.",
            confirmLabel = "Delete",
            onConfirm = {
                vm.deleteProfile(profile.id)
                revealing = revealing - profile.id
            },
            onDismiss = { deleting = null },
        )
    }
    if (confirmDeleteSelected) {
        val affected = state.clones.count { it.profileId in selection }
        ConfirmDialog(
            title = "Delete ${selection.size} ${if (selection.size == 1) "profile" else "profiles"}?",
            text = "The selected profiles and the $affected ${if (affected == 1) "clone" else "clones"} spawned from them will be removed. This cannot be undone.",
            confirmLabel = "Delete",
            onConfirm = {
                vm.deleteProfiles(selection)
                revealing = revealing - selection
                endSelection()
            },
            onDismiss = { confirmDeleteSelected = false },
        )
    }
    if (confirmClearAll) {
        ConfirmDialog(
            title = "Clear all profiles?",
            text = "All ${state.profiles.size} profiles and all ${state.clones.size} clones will be removed. " +
                "Export first if you want a backup. This cannot be undone.",
            confirmLabel = "Clear all",
            onConfirm = {
                vm.clearProfiles()
                revealing = emptySet()
                endSelection()
            },
            onDismiss = { confirmClearAll = false },
        )
    }
    if (showImport) {
        ImportDialog(
            onDismiss = { showImport = false },
            onImport = { raw ->
                vm.importProfiles(raw)
                showImport = false
            },
        )
    }
    exporting?.let { profiles ->
        val json = remember(profiles) { vm.exportProfilesJson(profiles) }
        val shareString = remember(profiles) { vm.exportProfilesShareString(profiles) }
        ProfileExportDialog(
            title = if (profiles.size == 1) "Export profile" else "Export ${profiles.size} profiles",
            json = json,
            shareString = shareString,
            onDismiss = { exporting = null },
        )
    }
}
