package com.emmaneyboy.multdnstt.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.emmaneyboy.multdnstt.ui.SPEED_HISTORY_SIZE
import com.emmaneyboy.multdnstt.ui.SpeedSample
import com.emmaneyboy.multdnstt.ui.theme.LocalPalette
import com.emmaneyboy.multdnstt.util.formatRate

/** Live download/upload line chart. New samples enter from the right edge. */
@Composable
fun SpeedChart(
    samples: List<SpeedSample>,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    val download = p.accentHi
    val upload = p.blue
    val grid = p.border
    val peak = samples.maxOfOrNull { maxOf(it.rxBps, it.txBps) } ?: 0.0
    val scaleMax = maxOf(peak * 1.15, 4096.0)
    val shape = RoundedCornerShape(12.dp)

    Column(modifier = modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(116.dp)
                .background(
                    Brush.verticalGradient(listOf(p.accent.copy(alpha = 0.10f), Color.Transparent)),
                    shape,
                )
                .border(1.dp, p.border, shape),
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val w = size.width
                val h = size.height
                val topPad = 26.dp.toPx()
                val bottomPad = 6.dp.toPx()
                val chartH = (h - topPad - bottomPad).coerceAtLeast(1f)
                for (i in 0..2) {
                    val y = topPad + chartH * i / 2f
                    drawLine(grid, Offset(0f, y), Offset(w, y), strokeWidth = 1.dp.toPx())
                }
                if (samples.size < 2) return@Canvas
                val step = w / (SPEED_HISTORY_SIZE - 1)
                val startX = w - (samples.size - 1) * step

                fun linePath(value: (SpeedSample) -> Double): Path {
                    val path = Path()
                    samples.forEachIndexed { index, sample ->
                        val x = startX + index * step
                        val frac = (value(sample) / scaleMax).toFloat().coerceIn(0f, 1f)
                        val y = topPad + chartH - frac * chartH
                        if (index == 0) path.moveTo(x, y) else path.lineTo(x, y)
                    }
                    return path
                }

                val rxPath = linePath { it.rxBps }
                val fill = Path().apply {
                    addPath(rxPath)
                    lineTo(w, topPad + chartH)
                    lineTo(startX, topPad + chartH)
                    close()
                }
                drawPath(
                    path = fill,
                    brush = Brush.verticalGradient(
                        colors = listOf(download.copy(alpha = 0.34f), download.copy(alpha = 0f)),
                        startY = topPad,
                        endY = topPad + chartH,
                    ),
                )
                drawPath(
                    rxPath,
                    download,
                    style = Stroke(width = 2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round),
                )
                drawPath(
                    linePath { it.txBps },
                    upload,
                    style = Stroke(width = 1.6.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round),
                )
            }
            Text(
                "THROUGHPUT · LAST ${SPEED_HISTORY_SIZE}S",
                color = p.faint,
                fontSize = 9.5.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 0.6.sp,
                modifier = Modifier
                    .align(Alignment.TopStart)
                    .padding(start = 10.dp, top = 6.dp),
                maxLines = 1,
            )
            Text(
                "Ceiling ${formatRate(scaleMax)}",
                color = p.faint,
                fontSize = 9.5.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(end = 10.dp, top = 6.dp),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (samples.size < 2) {
                Box(
                    modifier = Modifier
                        .align(Alignment.Center)
                        .padding(top = 12.dp)
                        .background(p.bg.copy(alpha = 0.55f), RoundedCornerShape(8.dp))
                        .padding(horizontal = 10.dp, vertical = 5.dp),
                ) {
                    Text(
                        if (samples.isEmpty()) "Paused · Disconnected" else "Collecting samples…",
                        color = p.muted,
                        fontSize = 10.5.sp,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = 0.5.sp,
                    )
                }
            }
        }
        Spacer(Modifier.height(6.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                LegendDot(download, "Download")
                LegendDot(upload, "Upload")
            }
            Text(
                "Peak ${formatRate(peak)}",
                color = p.muted,
                fontSize = 10.5.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun LegendDot(color: Color, label: String) {
    val p = LocalPalette.current
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(7.dp).background(color, CircleShape))
        Spacer(Modifier.width(5.dp))
        Text(
            label,
            color = p.muted,
            fontSize = 10.5.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}
