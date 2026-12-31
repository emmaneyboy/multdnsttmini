package com.emmaneyboy.multdnstt.ui.screens

import android.content.Intent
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.emmaneyboy.multdnstt.data.LogRepository
import com.emmaneyboy.multdnstt.engine.LogLine
import com.emmaneyboy.multdnstt.ui.MainViewModel
import com.emmaneyboy.multdnstt.ui.components.CompactTextField
import com.emmaneyboy.multdnstt.ui.components.Dot
import com.emmaneyboy.multdnstt.ui.components.PageHeader
import com.emmaneyboy.multdnstt.ui.components.PillButton
import com.emmaneyboy.multdnstt.ui.components.PillKind
import com.emmaneyboy.multdnstt.ui.components.SelectField
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette

@Composable
fun LogsScreen(vm: MainViewModel) {
    val p = LocalPalette.current
    val lines by LogRepository.lines.collectAsStateWithLifecycle()
    val clipboard = LocalClipboardManager.current
    val context = LocalContext.current

    var level by remember { mutableStateOf("debug") }
    var query by remember { mutableStateOf("") }
    var paused by remember { mutableStateOf(LogRepository.paused) }
    val filtered = remember(lines, level, query) {
        val needle = query.trim()
        lines.asReversed().filter { line ->
            LogRepository.levelRank(line.level) >= LogRepository.levelRank(level) &&
                (
                    needle.isEmpty() ||
                        line.msg.contains(needle, ignoreCase = true) ||
                        line.scope.contains(needle, ignoreCase = true) ||
                        line.level.contains(needle, ignoreCase = true)
                    )
        }
    }
    val warnCount = remember(lines) { lines.count { it.level == "warn" } }
    val errorCount = remember(lines) { lines.count { it.level == "error" } }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp),
    ) {
        Column(
            modifier = Modifier.padding(top = 14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            PageHeader(
                title = "Logs",
                subtitle = "${filtered.size} line(s) · newest first · " +
                    "$warnCount warn · $errorCount error",
                trailing = {
                    PillButton(
                        text = "Clear",
                        onClick = { vm.clearLogs() },
                        kind = PillKind.DANGER,
                        compact = true,
                        height = 34.dp,
                    )
                },
            )

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                SelectField(
                    value = level,
                    options = listOf(
                        "debug" to "All",
                        "info" to "Info",
                        "warn" to "Warn",
                        "error" to "Error",
                    ),
                    onSelect = { level = it },
                    modifier = Modifier.width(92.dp),
                    height = 38.dp,
                )
                CompactTextField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = "Search logs…",
                    modifier = Modifier.weight(1f),
                )
                PillButton(
                    text = if (paused) "Resume" else "Pause",
                    onClick = {
                        paused = !paused
                        vm.setLogsPaused(paused)
                    },
                    kind = if (paused) PillKind.PRIMARY else PillKind.SECONDARY,
                    icon = if (paused) Icons.Filled.PlayArrow else Icons.Filled.Pause,
                    compact = true,
                    height = 38.dp,
                )
            }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                PillButton(
                    text = "Copy",
                    onClick = {
                        clipboard.setText(AnnotatedString(LogRepository.exportText(level, query)))
                        vm.notifyActionCompleted("Logs copied")
                    },
                    kind = PillKind.SECONDARY,
                    icon = Icons.Filled.ContentCopy,
                    compact = true,
                    height = 34.dp,
                    modifier = Modifier.weight(1f),
                )
                PillButton(
                    text = "Export",
                    onClick = {
                        val intent = Intent(Intent.ACTION_SEND).apply {
                            type = "text/plain"
                            putExtra(Intent.EXTRA_TEXT, LogRepository.exportText(level, query))
                            putExtra(Intent.EXTRA_SUBJECT, "MultDnstt Mini logs")
                        }
                        runCatching { context.startActivity(Intent.createChooser(intent, "Export logs")) }
                    },
                    kind = PillKind.SECONDARY,
                    icon = Icons.Filled.Share,
                    compact = true,
                    height = 34.dp,
                    modifier = Modifier.weight(1f),
                )
            }
        }

        Spacer(Modifier.size(10.dp))

        val listShape = RoundedCornerShape(14.dp)
        LazyColumn(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .background(p.surface, listShape)
                .border(1.dp, p.border, listShape),
            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            if (filtered.isEmpty()) {
                item {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 36.dp, horizontal = 16.dp),
                    ) {
                        Text(
                            if (paused) "Log stream paused" else "No log lines match the current filters",
                            modifier = Modifier.fillMaxWidth(),
                            color = p.muted,
                            fontSize = 12.sp,
                            textAlign = TextAlign.Center,
                        )
                    }
                }
            }
            itemsIndexed(filtered) { _, line ->
                LogRow(line)
            }
        }

        Spacer(Modifier.size(14.dp))
    }
}

@Composable
private fun LogRow(line: LogLine) {
    val p = LocalPalette.current
    val levelColor: Color = when (line.level) {
        "error" -> p.red
        "warn" -> p.amber
        "info" -> p.blue
        else -> p.faint
    }
    val time = remember(line.t) {
        java.text.SimpleDateFormat("HH:mm:ss.SSS", java.util.Locale.US).format(java.util.Date(line.t))
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(p.surface2, RoundedCornerShape(8.dp))
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        Text(
            time,
            color = p.faint,
            fontFamily = FontFamily.Monospace,
            fontSize = 9.5.sp,
            maxLines = 1,
            modifier = Modifier.padding(top = 1.dp),
        )
        Dot(levelColor, modifier = Modifier.padding(top = 4.dp), size = 5.dp)
        Column(Modifier.weight(1f)) {
            Text(
                "${line.level.uppercase().take(1)} [${line.scope}]",
                color = levelColor,
                fontFamily = FontFamily.Monospace,
                fontSize = 9.5.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                line.msg,
                color = p.text,
                fontFamily = FontFamily.Monospace,
                fontSize = 11.sp,
                lineHeight = 15.sp,
            )
        }
    }
}
