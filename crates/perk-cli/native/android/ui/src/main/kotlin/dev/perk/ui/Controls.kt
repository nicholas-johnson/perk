package dev.perk.ui

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import dev.perk.core.Json
import dev.perk.core.ResolvedNode.Widget
import dev.perk.core.Val
import java.time.LocalDate
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlin.math.round

internal val LocalDismissMenu = staticCompositionLocalOf<() -> Unit> { {} }

private fun Widget.flag(key: String) = attrs[key]?.bool == true || attr(key) == "true"
private fun Widget.number(key: String, fallback: Double) =
    attr(key)?.toDoubleOrNull()?.takeIf { it.isFinite() } ?: fallback

/** State belongs to the screen. Only transient platform affordances (menus,
 * calendar dialogs and scroll positions) have composition-local state. */
@Composable
internal fun Control(w: Widget) {
    val session = LocalSession.current
    val app = LocalApp.current
    val label = w.attr("label").orEmpty()
    val value = w.attr("value").orEmpty()
    val enabled = !w.has("disabled") && !w.has("readonly")
    val style = Style(w)
    val m = Modifier.styled(style)
    val input: (String) -> Unit = { session.send(w.id, "input", it) }
    when (w.widget) {
        "Toggle", "Checkbox" -> {
            val checked = w.flag("value")
            val action = w.attr("action")
            val active = enabled && !(action != null && LocalPosting.current)
            val toggle = w.widget == "Toggle"
            Row(m.toggleable(checked, enabled = active, role = if (toggle) Role.Switch else Role.Checkbox) {
                if (action != null) app.submit(action, w.fields.orEmpty(), session) else input(it.toString())
            }.heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                if (toggle) Switch(checked, null, enabled = active) else Checkbox(checked, null, enabled = active)
                Text(label, Modifier.padding(start = 12.dp))
            }
        }
        "Picker", "RadioGroup", "SegmentedControl" -> {
            val options = w.attrs["options"]?.array.orEmpty().mapNotNull { it.string }
            val labels = w.attrs["labels"]?.array.orEmpty().mapNotNull { it.string }.takeIf { it.size == options.size } ?: options
            fun display(key: String) = labels.getOrNull(options.indexOf(key)) ?: key
            Column(m) {
                Text(label, Modifier.semantics { heading() })
                when (w.widget) {
                    "Picker" -> {
                        ControlMenu(display(value).ifEmpty { label }, Modifier, enabled) { close ->
                            for (option in options) DropdownMenuItem(
                                text = { Text(display(option)) },
                                modifier = Modifier.semantics { selected = option == value },
                                onClick = { close(); input(option) },
                            )
                        }
                    }
                    "RadioGroup" -> Column(Modifier.selectableGroup()) {
                        for (option in options) Row(
                            Modifier.selectable(option == value, enabled, Role.RadioButton) { input(option) }.heightIn(min = 48.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(option == value, null, enabled = enabled)
                            Text(display(option), Modifier.padding(start = 8.dp))
                        }
                    }
                    else -> SingleChoiceSegmentedButtonRow(Modifier.horizontalScroll(rememberScrollState())) {
                        options.forEachIndexed { i, option ->
                            SegmentedButton(option == value, { input(option) }, SegmentedButtonDefaults.itemShape(i, options.size), enabled = enabled) { Text(display(option)) }
                        }
                    }
                }
            }
        }
        "Slider", "Stepper" -> {
            val low = w.number("min", 0.0)
            val high = w.number("max", 100.0).coerceAtLeast(low)
            val step = w.number("step", 1.0).takeIf { it > 0 } ?: 1.0
            val current = w.number("value", low).coerceIn(low, high)
            fun set(n: Double) {
                val next = when {
                    n <= low -> low
                    n >= high -> high
                    else -> (low + round((n - low) / step) * step).coerceIn(low, high)
                }
                if (next.isFinite()) input(Val.Num(next).text)
            }
            Column(m) {
                Text("$label ${Val.Num(current).text}")
                if (w.widget == "Slider") {
                    val range = high - low
                    Slider(if (range > 0) ((current - low) / range).toFloat() else 0f,
                        { set(low + it * range) }, Modifier.semantics { contentDescription = label; stateDescription = value },
                        enabled = enabled && range > 0, steps = (round(range / step).toInt() - 1).takeIf { it in 1..1000 } ?: 0,
                        onValueChangeFinished = { session.send(w.id, "commit", Val.Num(current).text) })
                } else Row {
                    OutlinedButton({ set(current - step) }, Modifier.semantics { contentDescription = "Decrease $label" }, enabled && current > low) { Text("−") }
                    OutlinedButton({ set(current + step) }, Modifier.semantics { contentDescription = "Increase $label" }, enabled && current < high) { Text("+") }
                }
            }
        }
        "DatePicker", "TimePicker" -> CalendarControl(w, m, enabled, input)
        "Progress" -> LinearProgressIndicator(progress = { w.number("value", 0.0).coerceIn(0.0, 1.0).toFloat() }, modifier = m.semantics { contentDescription = label })
        "Spinner" -> Box(m) { CircularProgressIndicator(Modifier.semantics { contentDescription = label }) }
        "Spacer" -> {
            val axis = if (LocalVertical.current) "height" else "width"
            val flexible = style.values[axis] == null && style.values["grow"] == null
            Spacer(Modifier.styled(if (flexible) Style(style.values + ("grow" to Json.Num(1.0))) else style))
        }
        "Divider" -> HorizontalDivider(m)
        "Overlay" -> Box(m) { Nodes(w.children) }
        "Toolbar" -> Row(m.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(style.gap)) { Nodes(w.children) }
        "ToolbarItem" -> Line(w, false)
        "SplitView" -> {
            val configuration = androidx.compose.ui.platform.LocalConfiguration.current
            if (w.children.size == 2) {
                val frame = Modifier.styled(style, growsByDefault = true)
                if (!session.compact(configuration.screenWidthDp) && configuration.fontScale < 1.5f) {
                    Row(frame.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(style.gap)) {
                        Box(Modifier.widthIn(max = 800.dp).fillMaxWidth(0.4f), propagateMinConstraints = true) { NodeView(w.children[0]) }
                        Box(Modifier.weight(1f).fillMaxWidth(), propagateMinConstraints = true) { NodeView(w.children[1]) }
                    }
                } else {
                    Box(frame.fillMaxWidth(), propagateMinConstraints = true) { NodeView(w.children[if (w.has("open")) 1 else 0]) }
                }
            }
        }
        "Grid" -> {
            val large = androidx.compose.ui.platform.LocalConfiguration.current.fontScale >= 1.5f
            val minimum = w.number("minColumnWidth", 0.0).toFloat()
            val fixed = w.attr("columns")?.toIntOrNull()?.coerceIn(1, 64) ?: 2
            // Flex can request intrinsic sizes. Measure directly and preserve
            // each keyed cell's composition when the column count changes.
            androidx.compose.ui.layout.Layout(modifier = m, content = {
                for (item in keyed(w.children)) key(item.key) { Box { NodeView(item.node) } }
            }) { cells, bounds ->
                val gap = style.gap.roundToPx()
                val width = if (bounds.hasBoundedWidth) bounds.maxWidth else
                    cells.maxOfOrNull { it.maxIntrinsicWidth(bounds.maxHeight) } ?: 0
                val columns = when {
                    large || !bounds.hasBoundedWidth -> 1
                    minimum > 0 -> ((width + gap) / (minimum.coerceAtLeast(1f).dp.roundToPx().coerceAtLeast(1) + gap)).coerceAtLeast(1)
                    else -> fixed
                }
                val cellWidth = ((width - gap * (columns - 1)) / columns).coerceAtLeast(0)
                val limits = androidx.compose.ui.unit.Constraints(maxWidth = cellWidth)
                val rows = cells.map { it.measure(limits) }.chunked(columns)
                val heights = rows.map { row -> row.maxOf { it.height } }
                val height = heights.sum() + gap * (rows.size - 1).coerceAtLeast(0)
                layout(width, height.coerceIn(bounds.minHeight, bounds.maxHeight)) {
                    var y = 0
                    rows.forEachIndexed { index, row ->
                        row.forEachIndexed { col, cell -> cell.placeRelative(col * (cellWidth + gap), y) }
                        y += heights[index] + gap
                    }
                }
            }
        }
        "Pager", "Carousel" -> {
            val pages = keyed(w.children)
            val state = rememberPagerState { pages.size }
            HorizontalPager(state, m.fillMaxWidth(), key = { pages[it].key },
                contentPadding = PaddingValues(horizontal = if (w.widget == "Carousel") 28.dp else 0.dp),
                pageSpacing = style.gap) { NodeView(pages[it].node) }
        }
        "Icon" -> {
            val glyph = when (w.attr("name")) {
                "star" -> "★"; "heart" -> "♥"; "check" -> "✓"; "plus" -> "+"; "minus" -> "−"
                "search" -> "🔍"; "settings" -> "⚙"; "person" -> "👤"; "home" -> "⌂"
                "info" -> "ⓘ"; "trash" -> "🗑"; "bell" -> "🔔"
                else -> w.attr("name").orEmpty()
            }
            WithText(style) { Text(glyph, m.clearAndSetSemantics { if (label.isNotEmpty()) contentDescription = label }) }
        }
        "Avatar" -> {
            val url = app.client.url(w.attr("src").orEmpty())
            val image by produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, url) { this.value = Images.load(url)?.asImageBitmap() }
            Box(m.size(48.dp).clip(CircleShape)) {
                image?.let { Image(it, w.attr("alt"), Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
            }
        }
        "Badge" -> Badge(m) { Nodes(w.children) }
        "Section" -> Column(m, verticalArrangement = Arrangement.spacedBy(style.gap)) {
            w.attr("title")?.let { Text(it, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium) }
            Nodes(w.children)
        }
        "Disclosure" -> Column(m) {
            val open = w.flag("open")
            TextButton({ input((!open).toString()) }, Modifier.semantics { stateDescription = if (open) "Expanded" else "Collapsed" }) { Text(label) }
            if (open) Nodes(w.children)
        }
        "SwipeAction" -> {
            val click = { session.send(w.id, "click") }
            Row(m.pointerInput(w.id) {
                var offset = 0f
                detectHorizontalDragGestures(onDragStart = { offset = 0f }, onDragEnd = {
                    if (kotlin.math.abs(offset) >= 72.dp.toPx()) click()
                }) { _, dx -> offset += dx }
            }, verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) { Nodes(w.children) }
                TextButton(click) { Text(label) }
            }
        }
        "Menu" -> ControlMenu(label, m, true) { close ->
            CompositionLocalProvider(LocalDismissMenu provides close) { Nodes(w.children) }
        }
        "Alert", "Confirm", "Sheet", "Dialog", "Toast", "Snackbar" -> if (w.flag("open")) Presentation(w)
        else -> Line(w, vertical = true)
    }
}

@Composable
private fun ControlMenu(label: String, modifier: Modifier, enabled: Boolean, items: @Composable (() -> Unit) -> Unit) {
    var expanded by rememberSaveable { mutableStateOf(false) }
    val trigger = remember { FocusRequester() }
    val close: () -> Unit = {
        expanded = false
        trigger.requestFocus()
    }
    Box(modifier) {
        OutlinedButton({ expanded = true }, Modifier.focusRequester(trigger), enabled) { Text(label) }
        DropdownMenu(expanded && enabled, close) { items(close) }
    }
}

@Composable
private fun CalendarControl(w: Widget, m: Modifier, enabled: Boolean, input: (String) -> Unit) {
    val date = w.widget == "DatePicker"
    val raw = w.attr("value").orEmpty()
    val context = LocalContext.current
    val day = runCatching { LocalDate.parse(raw) }.getOrNull()
    val time = runCatching { LocalTime.parse(raw) }.getOrNull()
    val display = if (date) day?.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM))
        else time?.format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT))
    var show by rememberSaveable { mutableStateOf(false) }
    OutlinedButton({ show = true }, m, enabled) { Text(listOfNotNull(w.attr("label"), display).joinToString(" ")) }
    if (show && enabled) DisposableEffect(context, raw) {
        val dialog = if (date) {
            val d = day ?: LocalDate.now()
            DatePickerDialog(context, { _, year, month, n -> input(LocalDate.of(year, month + 1, n).toString()) }, d.year, d.monthValue - 1, d.dayOfMonth)
        } else {
            val t = time ?: LocalTime.now()
            TimePickerDialog(context, { _, h, min -> input(LocalTime.of(h, min).toString()) }, t.hour, t.minute, android.text.format.DateFormat.is24HourFormat(context))
        }
        dialog.setOnDismissListener { show = false }
        dialog.show()
        onDispose { dialog.setOnDismissListener(null); dialog.dismiss() }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Presentation(w: Widget) {
    val session = LocalSession.current
    val message = w.attr("message").orEmpty()
    val title = w.attr("title")
    var confirming by remember(w.id) { mutableStateOf(false) }
    fun close(event: String = "cancel") {
        if (w.flag("confirmLeave") && !confirming) {
            confirming = true
            return
        }
        if (w.handles(event)) session.send(w.id, event)
        session.send(w.id, "input", "false")
    }
    if (w.handles("dismiss")) {
        DisposableEffect(session, w.id) { onDispose(session.dismissal(w.id)) }
    }
    if (confirming) {
        AlertDialog(
            onDismissRequest = { confirming = false },
            title = { Text(session.message("discard", "Discard unsaved changes?")) },
            confirmButton = { TextButton({ close() }) { Text(session.message("leave", "Discard and leave")) } },
            dismissButton = { TextButton({ confirming = false }) { Text(session.message("stay", "Stay")) } }
        )
        return
    }
    when (w.widget) {
        "Toast", "Snackbar" -> {
            val timeout = LocalAccessibilityManager.current?.calculateRecommendedTimeoutMillis(3000, containsText = true) ?: 3000L
            LaunchedEffect(message) { kotlinx.coroutines.delay(timeout); close() }
            androidx.compose.ui.window.Popup(alignment = Alignment.BottomCenter) {
                Snackbar(Modifier.padding(12.dp).semantics { liveRegion = LiveRegionMode.Polite }) { Text(message) }
            }
        }
        "Sheet" -> ModalBottomSheet(onDismissRequest = { close() }) {
            title?.let { Text(it, Modifier.semantics { heading() }) }
            Column(Modifier.verticalScroll(rememberScrollState())) { Nodes(w.children) }
        }
        else -> AlertDialog(
            onDismissRequest = { close() },
            title = title?.let { { Text(it) } },
            text = { Column(Modifier.verticalScroll(rememberScrollState())) {
                if (message.isNotEmpty()) Text(message)
                Nodes(w.children)
            } },
            confirmButton = { TextButton({ close("confirm") }) { Text("OK") } },
            dismissButton = if (w.widget == "Confirm") ({ TextButton({ close() }) { Text("Cancel") } }) else null,
        )
    }
}
