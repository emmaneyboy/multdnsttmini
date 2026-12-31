package com.emmaneyboy.multdnstt.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Visibility
import androidx.compose.material.icons.filled.VisibilityOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextFieldColors
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.emmaneyboy.multdnstt.data.model.ResolverEntry
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.stateLabel

// ---------------------------------------------------------------------------
// Palette helpers
// ---------------------------------------------------------------------------

@Composable
fun stateColor(state: String): Color {
    val p = LocalPalette.current
    return when (state.lowercase()) {
        "healthy", "balancing", "verified", "ok" -> p.green
        "degraded", "recovering", "reconnecting", "connecting", "backing_off", "checking" -> p.amber
        "backoff", "quarantined", "failed", "error", "down", "unavailable" -> p.red
        "disabled", "stopped", "idle", "unknown", "none" -> p.faint
        else -> p.muted
    }
}

// ---------------------------------------------------------------------------
// Layout primitives
// ---------------------------------------------------------------------------

@Composable
fun AppCard(
    modifier: Modifier = Modifier,
    padding: Dp = 14.dp,
    background: Color? = null,
    borderColor: Color? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .animateContentSize()
            .background(background ?: p.surface, shape)
            .border(1.dp, borderColor ?: p.border, shape)
            .padding(padding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
        content = content,
    )
}

@Composable
fun Eyebrow(text: String, modifier: Modifier = Modifier, color: Color? = null) {
    val p = LocalPalette.current
    Text(
        text.uppercase(),
        modifier = modifier,
        color = color ?: p.faint,
        fontSize = 10.sp,
        fontWeight = FontWeight.Bold,
        letterSpacing = 1.2.sp,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

@Composable
fun PageHeader(
    title: String,
    subtitle: String? = null,
    modifier: Modifier = Modifier,
    trailing: (@Composable RowScope.() -> Unit)? = null,
) {
    val p = LocalPalette.current
    Row(
        modifier = modifier.fillMaxWidth(),
        verticalAlignment = Alignment.Bottom,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                title,
                color = p.text,
                fontSize = 21.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = (-0.3).sp,
            )
            if (subtitle != null) {
                Text(
                    subtitle,
                    color = p.muted,
                    fontSize = 12.sp,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }
        }
        if (trailing != null) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                content = trailing,
            )
        }
    }
}

@Composable
fun Note(
    text: String,
    modifier: Modifier = Modifier,
    warn: Boolean = false,
) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(10.dp)
    Text(
        text,
        modifier = modifier
            .fillMaxWidth()
            .background(if (warn) p.amberSoft else p.surface2, shape)
            .border(1.dp, if (warn) Color.Transparent else p.border, shape)
            .padding(horizontal = 11.dp, vertical = 9.dp),
        color = if (warn) p.amber else p.muted,
        fontSize = 11.5.sp,
        lineHeight = 16.sp,
    )
}

// ---------------------------------------------------------------------------
// Chips, dots, links
// ---------------------------------------------------------------------------

@Composable
fun Dot(color: Color, modifier: Modifier = Modifier, size: Dp = 7.dp) {
    Box(
        modifier
            .size(size)
            .background(color, CircleShape),
    )
}

@Composable
fun Chip(
    text: String,
    modifier: Modifier = Modifier,
    color: Color? = null,
    background: Color? = null,
    dot: Boolean = false,
) {
    val p = LocalPalette.current
    val fg = color ?: p.muted
    val shape = RoundedCornerShape(20.dp)
    Row(
        modifier = modifier
            .heightIn(min = 23.dp)
            .background(background ?: p.surface2, shape)
            .border(1.dp, if (background == null) p.border else Color.Transparent, shape)
            .padding(horizontal = 9.dp, vertical = 3.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        if (dot) {
            Box(Modifier.size(6.dp).background(fg, CircleShape))
        }
        Text(
            text,
            color = fg,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun AppChip(
    text: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(20.dp)
    val bg = if (selected) p.accentSoft else p.surface
    val borderColor = if (selected) p.accentHi.copy(alpha = 0.4f) else p.border2
    Box(
        modifier = modifier
            .height(32.dp)
            .alpha(if (enabled) 1f else 0.45f)
            .background(bg, shape)
            .border(1.dp, borderColor, shape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            color = if (selected) p.accentHi else p.muted,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
        )
    }
}

@Composable
fun ChipRow(
    items: List<Pair<String, String>>,
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        items.forEach { (value, label) ->
            AppChip(
                text = label,
                selected = selected == value,
                onClick = { onSelect(value) },
            )
        }
    }
}

@Composable
fun AppLink(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    color: Color? = null,
) {
    val p = LocalPalette.current
    Text(
        text,
        modifier = modifier
            .clickable(role = Role.Button, onClick = onClick)
            .padding(vertical = 2.dp),
        color = color ?: p.accentHi,
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
        maxLines = 1,
    )
}

// ---------------------------------------------------------------------------
// Buttons, switches, inputs
// ---------------------------------------------------------------------------

enum class PillKind { PRIMARY, SECONDARY, DANGER, AMBER, GHOST }

@Composable
fun PillButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: PillKind = PillKind.SECONDARY,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    height: Dp = 40.dp,
    compact: Boolean = false,
) {
    val p = LocalPalette.current
    val bg = when (kind) {
        PillKind.PRIMARY -> p.accent
        PillKind.SECONDARY -> p.surface
        PillKind.DANGER -> p.redSoft
        PillKind.AMBER -> p.amberSoft
        PillKind.GHOST -> Color.Transparent
    }
    val fg = when (kind) {
        PillKind.PRIMARY -> p.onAccent
        PillKind.SECONDARY -> p.text
        PillKind.DANGER -> p.red
        PillKind.AMBER -> p.amber
        PillKind.GHOST -> p.muted
    }
    val borderColor = when (kind) {
        PillKind.PRIMARY, PillKind.GHOST -> Color.Transparent
        PillKind.SECONDARY -> p.border2
        PillKind.DANGER -> p.red.copy(alpha = 0.45f)
        PillKind.AMBER -> p.amber.copy(alpha = 0.45f)
    }
    val shape = RoundedCornerShape(if (compact) 10.dp else 12.dp)
    Row(
        modifier = modifier
            .heightIn(min = height)
            .alpha(if (enabled) 1f else 0.45f)
            .background(bg, shape)
            .border(1.dp, borderColor, shape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = if (compact) 10.dp else 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        if (icon != null) {
            Icon(
                icon,
                contentDescription = null,
                tint = fg,
                modifier = Modifier.size(if (compact) 14.dp else 15.dp),
            )
            Spacer(Modifier.width(6.dp))
        }
        Text(
            text,
            color = fg,
            fontSize = if (compact) 11.5.sp else 12.5.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun CircleIconButton(
    icon: ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 38.dp,
    background: Color? = null,
    tint: Color? = null,
    enabled: Boolean = true,
) {
    val p = LocalPalette.current
    Box(
        modifier = modifier
            .size(size)
            .alpha(if (enabled) 1f else 0.45f)
            .background(background ?: p.surface, CircleShape)
            .border(1.dp, p.border, CircleShape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            icon,
            contentDescription = contentDescription,
            tint = tint ?: p.text,
            modifier = Modifier.size(if (size <= 32.dp) 15.dp else 17.dp),
        )
    }
}

@Composable
fun CopyButton(
    value: String,
    description: String,
    modifier: Modifier = Modifier,
    onCopied: () -> Unit = {},
) {
    val p = LocalPalette.current
    val clipboard = LocalClipboardManager.current
    Box(
        modifier = modifier
            .size(28.dp)
            .background(p.surface2, RoundedCornerShape(8.dp))
            .clickable(role = Role.Button) {
                clipboard.setText(AnnotatedString(value))
                onCopied()
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            Icons.Filled.ContentCopy,
            contentDescription = description,
            tint = p.muted,
            modifier = Modifier.size(14.dp),
        )
    }
}

@Composable
fun AppSwitch(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val p = LocalPalette.current
    val track by animateColorAsState(
        if (checked) p.accent else p.surface3,
        label = "switch track",
    )
    val thumb by animateColorAsState(
        if (checked) Color.White else p.muted,
        label = "switch thumb",
    )
    val thumbShape = CircleShape
    Box(
        modifier = modifier
            .alpha(if (enabled) 1f else 0.45f)
            .toggleable(
                value = checked,
                enabled = enabled,
                role = Role.Switch,
                onValueChange = onCheckedChange,
            )
            .padding(vertical = 5.dp),
    ) {
        Box(
            modifier = Modifier
                .size(width = 44.dp, height = 26.dp)
                .background(track, RoundedCornerShape(20.dp))
                .border(1.dp, if (checked) Color.Transparent else p.border2, RoundedCornerShape(20.dp))
                .padding(3.dp),
            contentAlignment = if (checked) Alignment.CenterEnd else Alignment.CenterStart,
        ) {
            Box(
                Modifier
                    .size(18.dp)
                    .background(thumb, thumbShape),
            )
        }
    }
}

@Composable
fun ProgressBar(
    fraction: Float,
    modifier: Modifier = Modifier,
    color: Color? = null,
    height: Dp = 6.dp,
) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(6.dp)
    val brush: Brush = if (color == null) {
        Brush.horizontalGradient(listOf(p.accent, p.accentHi))
    } else {
        SolidColor(color)
    }
    Box(
        modifier
            .height(height)
            .background(p.surface3, shape),
    ) {
        Box(
            Modifier
                .fillMaxWidth(fraction.coerceIn(0f, 1f))
                .fillMaxHeight()
                .background(brush, shape),
        )
    }
}

@Composable
fun MetaGrid(
    items: List<Pair<String, String>>,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    Column(modifier.fillMaxWidth()) {
        HorizontalDivider(color = p.border)
        Spacer(Modifier.height(8.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            items.forEach { (label, value) ->
                Column(Modifier.weight(1f)) {
                    Text(
                        label.uppercase(),
                        color = p.faint,
                        fontSize = 9.5.sp,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = 0.4.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        value,
                        color = p.text,
                        fontSize = 11.5.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
fun SegmentedControl(
    options: List<Pair<String, String>>,
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    val outer = RoundedCornerShape(12.dp)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .background(p.surface2, outer)
            .border(1.dp, p.border, outer)
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        options.forEach { (value, label) ->
            val on = value == selected
            Box(
                modifier = Modifier
                    .weight(1f)
                    .height(34.dp)
                    .background(if (on) p.surface else Color.Transparent, RoundedCornerShape(9.dp))
                    .clickable(role = Role.Tab) { onSelect(value) },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    label,
                    color = if (on) p.text else p.muted,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
fun SelectField(
    value: String,
    options: List<Pair<String, String>>,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
    height: Dp = 38.dp,
) {
    val p = LocalPalette.current
    var open by remember { mutableStateOf(false) }
    val label = options.firstOrNull { it.first == value }?.second ?: value
    val shape = RoundedCornerShape(10.dp)
    Box(modifier) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(height)
                .background(p.surface2, shape)
                .border(1.dp, p.border2, shape)
                .clickable(role = Role.Button) { open = true }
                .padding(horizontal = 11.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                label,
                modifier = Modifier.weight(1f),
                color = p.text,
                fontSize = 12.5.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Icon(
                Icons.Filled.ArrowDropDown,
                contentDescription = null,
                tint = p.muted,
                modifier = Modifier.size(18.dp),
            )
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEach { (optionValue, optionLabel) ->
                DropdownMenuItem(
                    text = {
                        Text(
                            optionLabel,
                            color = if (optionValue == value) p.accentHi else p.text,
                            fontSize = 12.5.sp,
                        )
                    },
                    onClick = {
                        open = false
                        onSelect(optionValue)
                    },
                )
            }
        }
    }
}

@Composable
fun CompactTextField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    mono: Boolean = false,
) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(10.dp)
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier.height(38.dp),
        singleLine = true,
        textStyle = TextStyle(
            color = p.text,
            fontSize = 12.5.sp,
            fontFamily = if (mono) FontFamily.Monospace else FontFamily.Default,
        ),
        cursorBrush = SolidColor(p.accentHi),
        decorationBox = { inner ->
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(p.surface2, shape)
                    .border(1.dp, p.border2, shape)
                    .padding(horizontal = 11.dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (value.isEmpty()) {
                    Text(
                        placeholder,
                        color = p.faint,
                        fontSize = 12.5.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                inner()
            }
        },
    )
}

@Composable
fun SheetMenuItem(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    danger: Boolean = false,
    enabled: Boolean = true,
) {
    val p = LocalPalette.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .alpha(if (enabled) 1f else 0.45f)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(
            icon,
            contentDescription = null,
            tint = if (danger) p.red else p.muted,
            modifier = Modifier.size(19.dp),
        )
        Text(
            label,
            color = if (danger) p.red else p.text,
            fontSize = 13.5.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

// ---------------------------------------------------------------------------
// Legacy-compatible cards & rows (restyled)
// ---------------------------------------------------------------------------

@Composable
fun SectionCard(
    title: String? = null,
    subtitle: String? = null,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val p = LocalPalette.current
    AppCard(modifier = modifier) {
        if (title != null) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(title, color = p.text, fontSize = 13.5.sp, fontWeight = FontWeight.Bold)
                    if (subtitle != null) {
                        Text(subtitle, color = p.muted, fontSize = 11.5.sp, lineHeight = 15.sp)
                    }
                }
                action?.invoke()
            }
        }
        content()
    }
}

@Composable
fun SectionHeader(
    title: String,
    subtitle: String? = null,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
) {
    val p = LocalPalette.current
    Row(
        modifier = modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, color = p.text, fontSize = 13.5.sp, fontWeight = FontWeight.Bold)
            if (subtitle != null) {
                Text(subtitle, color = p.muted, fontSize = 11.5.sp)
            }
        }
        action?.invoke()
    }
}

@Composable
fun CloneCard(
    title: String,
    subtitle: String,
    status: String,
    modifier: Modifier = Modifier,
    headerActions: @Composable RowScope.() -> Unit = { StateChip(status) },
    content: @Composable ColumnScope.() -> Unit,
) {
    val p = LocalPalette.current
    AppCard(modifier = modifier, padding = 12.dp) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title, color = p.text, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                Text(
                    subtitle,
                    color = p.muted,
                    fontSize = 11.sp,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            headerActions()
        }
        content()
    }
}

@Composable
fun ProfileCard(
    title: String,
    domain: String,
    cloneCount: Int,
    active: Boolean,
    selected: Boolean = false,
    modifier: Modifier = Modifier,
    leadingContent: @Composable RowScope.() -> Unit = {},
    trailingContent: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    val p = LocalPalette.current
    AppCard(
        modifier = modifier,
        borderColor = if (selected) p.accentHi else p.border,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            leadingContent()
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(title, color = p.text, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    if (active) {
                        Spacer(Modifier.width(8.dp))
                        Chip("active", color = p.accentHi, background = p.accentSoft)
                    }
                }
                Text(
                    domain,
                    color = p.muted,
                    fontSize = 11.sp,
                    fontFamily = FontFamily.Monospace,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    "$cloneCount ${if (cloneCount == 1) "clone" else "clones"}",
                    color = p.muted,
                    fontSize = 11.sp,
                )
            }
            trailingContent()
        }
        content()
    }
}

/** A card whose body folds away; the open/closed state survives rotation and tab switches. */
@Composable
fun CollapsibleCard(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    initiallyExpanded: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    val p = LocalPalette.current
    var expanded by rememberSaveable(title) { mutableStateOf(initiallyExpanded) }
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(p.surface, shape)
            .border(1.dp, p.border, shape),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable { expanded = !expanded }
                .padding(14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(title, color = p.text, fontSize = 13.5.sp, fontWeight = FontWeight.Bold)
                if (subtitle != null && expanded) {
                    Text(
                        subtitle,
                        color = p.muted,
                        fontSize = 11.5.sp,
                        lineHeight = 15.sp,
                    )
                }
            }
            Icon(
                if (expanded) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore,
                contentDescription = if (expanded) "Collapse" else "Expand",
                tint = p.muted,
            )
        }
        AnimatedVisibility(visible = expanded) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 14.dp, end = 14.dp, bottom = 14.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                content = content,
            )
        }
    }
}

@Composable
fun StatTile(
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    secondary: String? = null,
    accent: Color = Color.Unspecified,
) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(10.dp)
    Column(
        modifier = modifier
            .background(p.surface2, shape)
            .border(1.dp, p.border, shape)
            .padding(horizontal = 8.dp, vertical = 7.dp),
    ) {
        Text(
            label.uppercase(),
            color = p.faint,
            fontSize = 9.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.4.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(Modifier.height(1.dp))
        Text(
            value,
            color = if (accent == Color.Unspecified) p.text else accent,
            fontSize = 15.sp,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (secondary != null) {
            Text(
                secondary,
                color = p.muted,
                fontSize = 10.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
fun StatCard(
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    secondary: String? = null,
    accent: Color = Color.Unspecified,
) {
    StatTile(label, value, modifier, secondary, accent)
}

@Composable
fun StateChip(state: String, modifier: Modifier = Modifier) {
    val p = LocalPalette.current
    val fg = stateColor(state)
    val bg = when (state.lowercase()) {
        "healthy", "balancing", "verified", "ok" -> p.greenSoft
        "degraded", "recovering", "reconnecting", "connecting", "backing_off", "checking" -> p.amberSoft
        "backoff", "quarantined", "failed", "error", "down", "unavailable" -> p.redSoft
        else -> p.surface2
    }
    val label = stateLabel(state)
    Row(
        modifier = modifier
            .semantics {
                liveRegion = LiveRegionMode.Polite
                contentDescription = "Status: $label"
            }
            .heightIn(min = 23.dp)
            .background(bg, RoundedCornerShape(20.dp))
            .padding(horizontal = 9.dp, vertical = 3.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Box(Modifier.size(6.dp).background(fg, CircleShape))
        Text(
            label,
            color = fg,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
        )
    }
}

@Composable
fun StatusChip(state: String, modifier: Modifier = Modifier) {
    StateChip(state, modifier)
}

@Composable
fun LabeledSwitch(
    title: String,
    subtitle: String? = null,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val p = LocalPalette.current
    Row(
        modifier = modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, color = p.text, fontSize = 12.5.sp, fontWeight = FontWeight.Medium)
            if (subtitle != null) {
                Text(
                    subtitle,
                    color = p.muted,
                    fontSize = 11.5.sp,
                    lineHeight = 15.sp,
                )
            }
        }
        Spacer(Modifier.width(12.dp))
        AppSwitch(checked = checked, onCheckedChange = onCheckedChange, enabled = enabled)
    }
}

@Composable
private fun appFieldColors(): TextFieldColors {
    val p = LocalPalette.current
    return OutlinedTextFieldDefaults.colors(
        focusedTextColor = p.text,
        unfocusedTextColor = p.text,
        disabledTextColor = p.muted,
        focusedContainerColor = p.surface2,
        unfocusedContainerColor = p.surface2,
        disabledContainerColor = p.surface2,
        cursorColor = p.accentHi,
        focusedBorderColor = p.accentHi,
        unfocusedBorderColor = p.border2,
        disabledBorderColor = p.border,
        focusedLabelColor = p.accentHi,
        unfocusedLabelColor = p.muted,
        disabledLabelColor = p.faint,
        focusedPlaceholderColor = p.faint,
        unfocusedPlaceholderColor = p.faint,
        focusedSupportingTextColor = p.muted,
        unfocusedSupportingTextColor = p.muted,
        focusedLeadingIconColor = p.muted,
        unfocusedLeadingIconColor = p.muted,
        focusedTrailingIconColor = p.muted,
        unfocusedTrailingIconColor = p.muted,
    )
}

@Composable
fun LabeledField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    keyboardType: KeyboardType = KeyboardType.Text,
    singleLine: Boolean = true,
    enabled: Boolean = true,
    supportingText: String? = null,
    isError: Boolean = false,
    isSecret: Boolean = false,
) {
    val placeholderContent: (@Composable () -> Unit)? = if (placeholder != null) {
        { Text(placeholder.orEmpty()) }
    } else {
        null
    }
    val supportingContent: (@Composable () -> Unit)? = if (supportingText != null) {
        { Text(supportingText.orEmpty()) }
    } else {
        null
    }
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier.fillMaxWidth(),
        label = { Text(label) },
        placeholder = placeholderContent,
        singleLine = singleLine,
        enabled = enabled,
        isError = isError,
        keyboardOptions = KeyboardOptions(keyboardType = keyboardType),
        visualTransformation = if (isSecret) PasswordVisualTransformation() else VisualTransformation.None,
        supportingText = supportingContent,
        minLines = if (singleLine) 1 else 4,
        maxLines = if (singleLine) 1 else 10,
        shape = RoundedCornerShape(10.dp),
        colors = appFieldColors(),
        textStyle = TextStyle(fontSize = 12.5.sp),
    )
}

@Composable
fun NumberField(
    label: String,
    value: Int,
    onValueChange: (Int) -> Unit,
    modifier: Modifier = Modifier,
    supportingText: String? = null,
    enabled: Boolean = true,
) {
    val supportingContent: (@Composable () -> Unit)? = if (supportingText != null) {
        { Text(supportingText.orEmpty()) }
    } else {
        null
    }
    OutlinedTextField(
        value = value.toString(),
        onValueChange = { text ->
            val digits = text.filter { it.isDigit() }.take(6)
            onValueChange(digits.toIntOrNull() ?: 0)
        },
        modifier = modifier.fillMaxWidth(),
        label = { Text(label) },
        singleLine = true,
        enabled = enabled,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
        supportingText = supportingContent,
        shape = RoundedCornerShape(10.dp),
        colors = appFieldColors(),
        textStyle = TextStyle(fontSize = 12.5.sp),
    )
}

@Composable
fun KeyValueRow(
    label: String,
    value: String,
    monospace: Boolean = false,
    modifier: Modifier = Modifier,
    valueColor: Color? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    val p = LocalPalette.current
    Column(modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                label,
                modifier = Modifier.weight(1f),
                color = p.muted,
                fontSize = 12.sp,
            )
            Text(
                value,
                color = valueColor ?: p.text,
                fontSize = if (monospace) 11.5.sp else 12.sp,
                fontWeight = if (monospace) FontWeight.Normal else FontWeight.Medium,
                fontFamily = if (monospace) FontFamily.Monospace else null,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            trailing?.invoke()
        }
        HorizontalDivider(color = p.border)
    }
}

@Composable
fun SecretRow(
    label: String,
    value: String,
    revealed: Boolean,
    onToggle: () -> Unit,
) {
    val p = LocalPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, color = p.muted, fontSize = 11.sp)
            Text(
                if (revealed) value.ifEmpty { "—" } else if (value.isEmpty()) "—" else "••••••••••••",
                color = p.text,
                fontSize = 12.sp,
                fontFamily = FontFamily.Monospace,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (value.isNotEmpty()) {
            PillButton(
                text = if (revealed) "Hide" else "Show",
                onClick = onToggle,
                kind = PillKind.GHOST,
                compact = true,
                height = 30.dp,
            )
        }
    }
}

@Composable
fun ConfirmDialog(
    title: String,
    text: String,
    confirmLabel: String = "Confirm",
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(text) },
        confirmButton = {
            TextButton(onClick = {
                onConfirm()
                onDismiss()
            }) { Text(confirmLabel) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    )
}

@Composable
fun EmptyState(
    icon: ImageVector,
    title: String,
    text: String,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
) {
    val p = LocalPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 24.dp, horizontal = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            modifier = Modifier
                .size(48.dp)
                .background(p.accentSoft, RoundedCornerShape(14.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                icon,
                contentDescription = null,
                modifier = Modifier.size(24.dp),
                tint = p.accentHi,
            )
        }
        Text(title, color = p.text, fontSize = 14.sp, fontWeight = FontWeight.Bold)
        Text(
            text,
            color = p.muted,
            fontSize = 12.sp,
            lineHeight = 17.sp,
        )
        if (actionLabel != null && onAction != null) {
            PillButton(text = actionLabel, onClick = onAction, kind = PillKind.PRIMARY)
        }
    }
}

@Composable
fun LoadingState(
    title: String = "Loading",
    text: String? = null,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(vertical = 28.dp, horizontal = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        CircularProgressIndicator(
            modifier = Modifier
                .size(30.dp)
                .semantics { contentDescription = title },
            color = p.accentHi,
            strokeWidth = 2.5.dp,
        )
        Text(title, color = p.text, fontSize = 13.sp, fontWeight = FontWeight.Bold)
        if (text != null) {
            Text(
                text,
                color = p.muted,
                fontSize = 11.5.sp,
            )
        }
    }
}

@Composable
fun ErrorState(
    title: String,
    text: String,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    val shape = RoundedCornerShape(12.dp)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(p.redSoft, shape)
            .border(1.dp, p.red.copy(alpha = 0.35f), shape)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(title, color = p.red, fontSize = 13.sp, fontWeight = FontWeight.Bold)
        Text(text, color = p.red, fontSize = 11.5.sp)
        if (actionLabel != null && onAction != null) {
            PillButton(text = actionLabel, onClick = onAction, kind = PillKind.DANGER, compact = true)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ResolverChips(
    resolvers: List<ResolverEntry>,
    selectedIds: List<String>,
    onToggle: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    if (resolvers.isEmpty()) {
        Text(
            "No resolvers available — add one on the Resolvers tab.",
            color = p.muted,
            fontSize = 11.5.sp,
        )
        return
    }
    FlowRow(
        modifier = modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        resolvers.forEach { resolver ->
            AppChip(
                text = "${resolver.name.ifBlank { resolver.address }} · ${resolver.type.uppercase()}",
                selected = resolver.id in selectedIds,
                enabled = resolver.enabled,
                onClick = { onToggle(resolver.id) },
            )
        }
    }
}

@Composable
fun ChoiceChips(
    options: List<Pair<String, String>>,
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    FlowRowOptions(options, selected, onSelect, modifier)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FlowRowOptions(
    options: List<Pair<String, String>>,
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier,
) {
    FlowRow(
        modifier = modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        options.forEach { (value, label) ->
            AppChip(
                text = label,
                selected = value == selected,
                onClick = { onSelect(value) },
            )
        }
    }
}

@Composable
fun IconTextButton(
    icon: ImageVector,
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    PillButton(
        text = text,
        onClick = onClick,
        modifier = modifier,
        kind = PillKind.GHOST,
        icon = icon,
        compact = true,
        height = 34.dp,
    )
}

@Composable
fun PrimaryActionButton(
    label: String,
    icon: ImageVector? = null,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    PillButton(
        text = label,
        onClick = onClick,
        modifier = modifier,
        kind = PillKind.PRIMARY,
        icon = icon,
        enabled = enabled,
        height = 48.dp,
    )
}
