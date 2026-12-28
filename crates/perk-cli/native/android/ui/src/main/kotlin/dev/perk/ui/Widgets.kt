package dev.perk.ui

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.animation.animateContentSize
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.semantics.onLongClick
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.perk.core.AppModel
import dev.perk.core.SelectedFile
import dev.perk.core.StreamingFile
import dev.perk.core.streamUpload
import dev.perk.core.UploadState
import dev.perk.core.readSelection
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import dev.perk.core.ResolvedNode
import dev.perk.core.ScreenSession
import kotlinx.coroutines.launch

/** The screen the widgets being drawn belong to. */
internal val LocalSession = staticCompositionLocalOf<ScreenSession> { error("no screen") }

internal val LocalApp = staticCompositionLocalOf<AppModel> { error("no app") }

/** True while a `<Button action>` on this screen waits for its answer. */
internal val LocalPosting = compositionLocalOf { false }

/** True for a row of a `<List>`, which the list itself makes pressable. */
internal val LocalInList = compositionLocalOf { false }

/** A node with a name that is its own among its siblings. */
internal class Keyed(val key: String, val node: ResolvedNode)

/**
 * Names each node, so Compose keeps a widget's focus and scroll position
 * from one resolve to the next.
 */
internal fun keyed(nodes: List<ResolvedNode>): List<Keyed> {
    val seen = HashMap<String, Int>()
    return nodes.mapIndexed { i, node ->
        var key = when (node) {
            is ResolvedNode.Text -> "text $i"
            is ResolvedNode.Widget -> node.id
            is ResolvedNode.Loading -> "loading ${node.id}"
            is ResolvedNode.Failed -> "failed ${node.id}"
        }
        // Two items of an `{#each}` can share a key. Widgets cannot.
        val count = seen[key] ?: 0
        seen[key] = count + 1
        if (count > 0) key += " again $count"
        Keyed(key, node)
    }
}

/** A list of nodes, one widget each. */
@Composable
internal fun Nodes(nodes: List<ResolvedNode>) {
    for (item in keyed(nodes)) {
        key(item.key) { NodeView(item.node) }
    }
}

@Composable
internal fun NodeView(node: ResolvedNode) {
    when (node) {
        is ResolvedNode.Text -> Text(node.text)
        is ResolvedNode.Widget -> WidgetView(node)
        is ResolvedNode.Loading -> Box(Modifier.fillMaxWidth().padding(vertical = 12.dp).semantics { contentDescription = "Loading" }, contentAlignment = Alignment.Center) {
            CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.5.dp)
        }
        is ResolvedNode.Failed -> {
            val session = LocalSession.current
            Column(Modifier.fillMaxWidth().padding(vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(node.message, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
                OutlinedButton(onClick = { session.retry(node.source) }) { Text(session.message("retry", "Retry")) }
            }
        }
    }
}

@Composable
internal fun WidgetView(w: ResolvedNode.Widget) {
    when (w.widget) {
        "Preference" -> Unit
        "Map" -> MapWidget(w)
        "Chart" -> ChartWidget(w)
        "Canvas" -> CanvasWidget(w)
        "RichText" -> RichTextWidget(w)
        "Download" -> DownloadWidget(w)
        "Purchase", "RestorePurchases" -> PurchaseWidget(w) // PERK_STORE
        "Text" -> TextWidget(w)
        "Button" -> ButtonWidget(w)
        "TextField", "SearchField" -> FieldWidget(w)
        "FilePicker", "PhotoPicker", "Camera" -> FilePickerWidget(w)
        "Video", "Audio" -> MediaWidget(w)
        "Image" -> ImageWidget(w)
        "Row" -> RowWidget(w)
        "NativeView" -> NativeHost(w)
        "List" -> ListWidget(w)
        "Scroll" -> ScrollWidget(w)
        "WebView" -> WebWidget(w)
        "Screen", "Stack", "Sidebar", "Detail" -> Line(w, vertical = true)
        else -> Control(w)
    }
}

/** The text a widget holds, joined. `<Text>` takes text only. */
internal fun textOf(w: ResolvedNode.Widget): String = w.children.filterIsInstance<ResolvedNode.Text>().joinToString(" ") { it.text }

private fun epoch(n: Double) = if (n > 100_000_000_000) n.toLong() else (n * 1000).toLong()

private fun formatInstant(value: String, abbreviated: Boolean, zone: Boolean, locale: java.util.Locale): String? {
    val instant = runCatching { java.time.Instant.parse(value) }.getOrNull()
        ?: runCatching { java.time.OffsetDateTime.parse(value).toInstant() }.getOrNull()
        ?: return null
    val local = instant.atZone(java.time.ZoneId.systemDefault())
    val date = java.time.format.DateTimeFormatter.ofLocalizedDateTime(
        if (abbreviated) java.time.format.FormatStyle.MEDIUM else java.time.format.FormatStyle.LONG,
        java.time.format.FormatStyle.SHORT,
    ).withLocale(locale)
    val text = local.format(date)
    return if (zone) text + " " + local.zone.getDisplayName(java.time.format.TextStyle.SHORT, locale) else text
}

private fun formatStamp(millis: Long, mode: String, locale: java.util.Locale): String {
    if (mode == "notification") {
        return android.text.format.DateUtils.getRelativeTimeSpanString(millis, System.currentTimeMillis(), android.text.format.DateUtils.MINUTE_IN_MILLIS, android.text.format.DateUtils.FORMAT_ABBREV_RELATIVE).toString()
    }
    val date = java.util.Date(millis)
    val today = android.text.format.DateUtils.isToday(millis)
    val format = when {
        mode == "detail" -> java.text.DateFormat.getDateTimeInstance(java.text.DateFormat.MEDIUM, java.text.DateFormat.SHORT, locale)
        today -> java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT, locale)
        else -> java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM, locale)
    }
    return format.format(date)
}

/** `<Stack>` and `<Row>`: children in a line. */
@Composable
internal fun Line(w: ResolvedNode.Widget, vertical: Boolean, inside: Modifier = Modifier) {
    val style = Style(w)
    // A stack stretches its children across. A row centres them.
    val align = style.word("align") ?: if (vertical) "stretch" else "center"
    val modifier = Modifier.styled(style, inside = inside)
    WithText(style) {
        Flex(vertical, style.gap, align, style.word("justify") ?: "start", modifier) {
            CompositionLocalProvider(LocalVertical provides vertical, LocalInList provides false) {
                Nodes(w.children)
            }
        }
    }
}

@Composable
private fun RowWidget(w: ResolvedNode.Widget) {
    val configuration = androidx.compose.ui.platform.LocalConfiguration.current
    val vertical = w.stacks(compact = LocalSession.current.compact(configuration.screenWidthDp), largeText = configuration.fontScale >= 1.5f)
    val href = w.attr("href")
    if (href == null || LocalInList.current) {
        // A linked row of a list is pressed anywhere across the list.
        Line(w, vertical = vertical)
    } else {
        val app = LocalApp.current
        val session = LocalSession.current
        Line(w, vertical = vertical, inside = Modifier.clickable(role = Role.Button) { app.open(href, session) })
    }
}

private val emphasis = Regex("""\*\*([^*\n]+)\*\*|\*([^*\n]+)\*""")

@Composable
private fun TextWidget(w: ResolvedNode.Widget) {
    val style = Style(w)
    val align = when (style.word("align")) {
        "center" -> TextAlign.Center
        "end" -> TextAlign.End
        else -> TextAlign.Start
    }
    val session = LocalSession.current
    var modifier = Modifier.styled(style)
    if (w.has("animate")) modifier = modifier.animateContentSize()
    if (w.handles("tap") || w.handles("longpress")) {
        modifier = modifier.combinedClickable(
            onLongClick = if (w.handles("longpress")) ({ session.send(w.id, "longpress") }) else null,
            onClick = { if (w.handles("tap")) session.send(w.id, "tap") else session.send(w.id, "longpress") })
    }
    val locale = w.attr("locale")?.let { java.util.Locale.forLanguageTag(it) } ?: androidx.compose.ui.platform.LocalConfiguration.current.locales[0] ?: java.util.Locale.getDefault()
    val fallback = w.attr("message")?.let { session.message(it, textOf(w), locale) } ?: textOf(w)
    val n = w.attr("value")?.toDoubleOrNull()?.takeIf { it.isFinite() }
    val value = if (w.attr("format") == "instant") formatInstant(w.attr("value").orEmpty(), w.has("abbreviated"), w.has("zone"), locale) ?: fallback
    else if (n == null) fallback else when (w.attr("format")) {
        "date" -> java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM, locale).format(java.util.Date(n.toLong()))
        "relative" -> android.text.format.DateUtils.getRelativeTimeSpanString(epoch(n), System.currentTimeMillis(), android.text.format.DateUtils.MINUTE_IN_MILLIS).toString()
        "stamp" -> formatStamp(epoch(n), w.attr("mode") ?: "compact", locale)
        "number" -> java.text.NumberFormat.getNumberInstance(locale).format(n)
        "currency" -> runCatching {
            java.text.NumberFormat.getCurrencyInstance(locale).apply {
                val unit = java.util.Currency.getInstance(w.attr("currency"))
                currency = unit
                minimumFractionDigits = unit.defaultFractionDigits
                maximumFractionDigits = unit.defaultFractionDigits
            }.format(n)
        }.getOrDefault(fallback)
        "plural" -> {
            val form = android.icu.text.PluralRules.forLocale(locale).select(n)
            (w.attr(form) ?: w.attr("other") ?: fallback).replace("#", java.text.NumberFormat.getNumberInstance(locale).format(n))
        }
        else -> fallback
    }
    val rich = buildAnnotatedString {
        var start = 0
        if (w.attr("format") == "rich") {
            for (match in emphasis.findAll(value)) {
                append(value.substring(start, match.range.first))
                val bold = match.groups[1] != null
                withStyle(if (bold) SpanStyle(fontWeight = FontWeight.Bold) else SpanStyle(fontStyle = FontStyle.Italic)) {
                    append(match.groupValues[if (bold) 1 else 2])
                }
                start = match.range.last + 1
            }
        }
        append(value.substring(start))
    }
    WithText(style) {
        if (w.has("selectable")) SelectionContainer { Text(rich, modifier, textAlign = align) }
        else Text(rich, modifier, textAlign = align)
    }
}

/**
 * A button's look, from its `background`:
 *
 * - none written: Material's tonal button
 * - `none`: text only
 * - `accent`, `danger`, `success`: Material's filled button, in that colour
 * - `surface`, `raised`: the tonal button
 *
 * These are Material's own buttons, so a pressed, disabled or high-contrast
 * button looks the way the platform draws one.
 */
@Composable
private fun ButtonWidget(w: ResolvedNode.Widget) {
    val app = LocalApp.current
    val session = LocalSession.current
    val style = Style(w)
    val action = w.attr("action")
    val enabled = !(w.has("disabled") || ((action != null || w.has("command")) && LocalPosting.current))
    val dismiss = LocalDismissMenu.current
    var confirming by remember(w.id) { mutableStateOf(false) }
    if (confirming) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { confirming = false },
            title = { Text("Discard unsaved changes?") },
            confirmButton = {
                TextButton(onClick = {
                    confirming = false
                    w.attr("href")?.let { app.open(it, session) }
                }) { Text("Discard and leave") }
            },
            dismissButton = { TextButton(onClick = { confirming = false }) { Text("Stay") } },
        )
    }
    val press: () -> Unit = {
        dismiss()
        val href = w.attr("href")
        when {
            w.handles("click") -> session.send(w.id, "click")
            href != null && w.has("confirmLeave") -> confirming = true
            href != null -> app.open(href, session)
            w.has("profile") -> app.selectProfile(w.attr("profile")?.takeIf { it.isNotEmpty() }, session)
            w.has("refresh") -> w.attr("refresh")?.let { session.refresh(it) }
            w.has("command") -> session.submit(w)
            action != null -> app.submit(action, w.fields ?: emptyList(), session, w.attr("reset"))
            else -> w.attr("more")?.let { session.more(it) }
        }
    }

    val width = style.number("width")
    val height = style.number("height")
    var modifier = Modifier.layoutId(FlexChild(style.grow, width != null, height != null))
    if (width != null) modifier = modifier.width(width.dp)
    if (height != null) modifier = modifier.height(height.dp)
    // A plain text child otherwise exposes a second, always-enabled node
    // even when the button is disabled. Keep the name on the button itself.
    // "more" controls can replace their text with a dynamic retry message.
    val label = w.attr("label") ?: if (!w.has("more") && !w.handles("longpress")) {
        (w.children.singleOrNull() as? ResolvedNode.Text)?.text
    } else null
    if (w.handles("longpress")) {
        val longPress = { session.send(w.id, "longpress") }
        val area = modifier.combinedClickable(enabled = enabled, role = Role.Button,
            onLongClick = longPress, onClick = press)
        Box(area.then(if (label == null) Modifier else Modifier.clearAndSetSemantics {
            contentDescription = label
            role = Role.Button
            if (enabled) {
                onClick { press(); true }
                onLongClick { longPress(); true }
            } else disabled()
        }).padding(12.dp)) { Nodes(w.children) }
        return
    }
    if (!label.isNullOrEmpty()) {
        // The label is what a screen reader says in place of the button's text.
        modifier = modifier.clearAndSetSemantics {
            contentDescription = label
            role = Role.Button
            if (enabled) onClick { press(); true } else disabled()
        }
    }

    val shape = style.number("radius")?.let { RoundedCornerShape(it.dp) }
    val color = style.color() ?: Color.Unspecified
    val scheme = MaterialTheme.colorScheme
    // The button's colour is its content colour, which the look applies.
    val inner = style.without("color")
    val content: @Composable () -> Unit = {
        WithText(inner) {
            val only = w.children.singleOrNull()
            if (w.attr("more") != null && session.view.collectAsState().value.pageError == w.attr("more")) {
                Text("Could not load more. Retry")
            } else if (only is ResolvedNode.Text) {
                Text(only.text)
            } else {
                Flex(vertical = false, gap = if (style.gap > 0.dp) style.gap else 6.dp, align = "center", justify = "start") {
                    CompositionLocalProvider(LocalVertical provides false) { Nodes(w.children) }
                }
            }
        }
    }
    when (val background = style.word("background")) {
        "none" -> TextButton(
            onClick = press,
            modifier = modifier,
            enabled = enabled,
            shape = shape ?: ButtonDefaults.textShape,
            colors = ButtonDefaults.textButtonColors(contentColor = color),
            contentPadding = if (style.hasPadding) style.padding else ButtonDefaults.TextButtonContentPadding,
        ) { content() }
        "accent", "danger", "success" -> {
            val fill = when (background) {
                "danger" -> scheme.error
                "success" -> successColor()
                else -> scheme.primary
            }
            val on = when (background) {
                "danger" -> scheme.onError
                "success" -> scheme.surface
                else -> scheme.onPrimary
            }
            Button(
                onClick = press,
                modifier = modifier,
                enabled = enabled,
                shape = shape ?: ButtonDefaults.shape,
                colors = ButtonDefaults.buttonColors(containerColor = fill, contentColor = if (color == Color.Unspecified) on else color),
                contentPadding = if (style.hasPadding) style.padding else ButtonDefaults.ContentPadding,
            ) { content() }
        }
        else -> FilledTonalButton(
            onClick = press,
            modifier = modifier,
            enabled = enabled,
            shape = shape ?: ButtonDefaults.filledTonalShape,
            colors = ButtonDefaults.filledTonalButtonColors(contentColor = color),
            contentPadding = if (style.hasPadding) style.padding else ButtonDefaults.ContentPadding,
        ) { content() }
    }
}

@Composable
private fun FieldWidget(w: ResolvedNode.Widget) {
    val session = LocalSession.current
    val value = w.attr("value") ?: ""
    var field by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    // What was typed and sent to the screen, and has not come back yet.
    val sent = remember { ArrayList<String>() }
    LaunchedEffect(value) {
        val at = sent.indexOf(value)
        if (at >= 0) {
            // The screen caught up with the typing.
            sent.subList(0, at + 1).clear()
        } else if (value != field.text) {
            // The screen changed the value: a handler, or a fresh start.
            sent.clear()
            field = TextFieldValue(value, TextRange(value.length))
        }
    }

    val multiline = w.has("multiline")
    val rows = if (multiline) w.attr("rows")?.toIntOrNull()?.coerceIn(2, 20) ?: 4 else 1
    val kind = w.attr("kind")
    val keyboard = when (kind) {
        "password" -> KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Password)
        "email" -> KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Email)
        "number" -> KeyboardOptions(keyboardType = KeyboardType.Decimal)
        "url" -> KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Uri)
        else -> KeyboardOptions(capitalization = KeyboardCapitalization.Sentences)
    }
    val placeholder = w.attr("placeholder") ?: ""
    val label = w.attr("label") ?: placeholder
    val focus = remember { androidx.compose.ui.focus.FocusRequester() }
    LaunchedEffect(w.has("focus")) { if (w.has("focus")) focus.requestFocus() }
    val error = w.attr("error")?.takeIf { it.isNotEmpty() }
    var modifier = Modifier.styled(Style(w)).focusRequester(focus).onFocusChanged {
        if (w.handles("focus")) session.send(w.id, "focus", it.isFocused.toString())
    }
    if (label.isNotEmpty()) modifier = modifier.semantics { contentDescription = label }
    OutlinedTextField(
        value = field,
        isError = error != null,
        supportingText = if (error == null) null else ({ Text(error) }),
        onValueChange = { now ->
            val changed = now.text != field.text
            field = now
            if (changed && w.handles("input") && now.text != value) {
                sent.add(now.text)
                session.send(w.id, "input", now.text)
            }
        },
        modifier = modifier,
        placeholder = if (placeholder.isEmpty()) null else ({ Text(placeholder) }),
        singleLine = !multiline,
        minLines = rows,
        maxLines = rows,
        enabled = !w.has("disabled"),
        readOnly = w.has("readonly"),
        keyboardOptions = when {
            w.widget == "SearchField" -> keyboard.copy(imeAction = ImeAction.Search)
            w.handles("submit") -> keyboard.copy(imeAction = ImeAction.Done)
            else -> keyboard
        },
        keyboardActions = KeyboardActions(
            onSearch = { session.send(w.id, "submit") },
            onDone = { session.send(w.id, "submit") },
        ),
        visualTransformation = if (kind == "password") PasswordVisualTransformation() else VisualTransformation.None,
    )
}

@Composable
private fun ImageWidget(w: ResolvedNode.Widget) {
    if (w.has("zoom")) {
        ZoomImage(w)
        return
    }
    val app = LocalApp.current
    val style = Style(w)
    val alt = w.attr("alt") ?: ""
    val session = LocalSession.current
    val source = w.attr("src").orEmpty()
    val collection = w.attr("collection")
    val bitmap by produceState<ImageBitmap?>(null, session, collection, source) {
        value = null
        value = when {
            collection != null -> session.attachment(collection, source)?.let { bytes ->
                withContext(Dispatchers.IO) { Images.decode(bytes)?.asImageBitmap() }
            }
            else -> {
                val local = session.staged(source)
                if (local != null) withContext(Dispatchers.IO) { Images.decode(local)?.asImageBitmap() }
                else Images.load(app.client.url(source))?.asImageBitmap()
            }
        }
    }
    val width = style.number("width")
    val height = style.number("height")
    var modifier = Modifier.styled(style).clip(RoundedCornerShape((style.number("radius") ?: 0f).dp))
    val loaded = bitmap
    if (loaded == null) {
        // Nothing yet, or nothing at all. The room a size asks for is kept.
        Box(modifier)
        return
    }
    // The picture keeps its shape: it fits a box given whole, and fills
    // the width when the height is left open.
    if (height == null && loaded.height > 0) {
        if (width == null) modifier = modifier.fillMaxWidth()
        modifier = modifier.aspectRatio(loaded.width.toFloat() / loaded.height.toFloat())
    }
    // An image with no `alt` is decoration, and a screen reader skips it.
    Image(loaded, contentDescription = alt.ifEmpty { null }, modifier = modifier, contentScale = ContentScale.Fit)
}

/**
 * Gives a scrolling widget a height when nothing above it did, as when one
 * is put inside another. Compose refuses to scroll in endless room.
 */
@Composable
internal fun Modifier.boundedHeight(): Modifier {
    val fallback = LocalWindowInfo.current.containerSize.height
    return layout { measurable, constraints ->
        val limited = if (constraints.hasBoundedHeight) constraints else constraints.copy(maxHeight = maxOf(fallback, constraints.minHeight))
        val placeable = measurable.measure(limited)
        layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ListWidget(w: ResolvedNode.Widget) {
    val app = LocalApp.current
    val session = LocalSession.current
    val style = Style(w)
    val scope = rememberCoroutineScope()
    var refreshing by remember { mutableStateOf(false) }
    val live = w.children as? dev.perk.core.IndexedRows
    val items = if (live == null) keyed(w.children) else emptyList()
    val count = live?.size ?: items.size
    fun rowKey(index: Int) = live?.slots?.get(index)?.id ?: items[index].key
    val modifier = Modifier.styled(style.without("padding"), growsByDefault = true).boundedHeight()
    // A list that was given its height fills it, so a pull anywhere in it
    // is felt. One that was not is as tall as its rows.
    val given = style.number("height") != null || style.grow > 0f || (LocalVertical.current && style.values["grow"] == null)
    WithText(style) {
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = {
                scope.launch {
                    refreshing = true
                    session.refresh()
                    refreshing = false
                }
            },
            modifier = modifier,
        ) {
            val saved = session.listPositions[w.id]
            val start = remember(w.id) {
                if (saved == null) -1 else (0 until count).firstOrNull { rowKey(it) == saved.first } ?: -1
            }
            val scroll = rememberLazyListState(start.coerceAtLeast(0), if (start < 0) 0 else saved!!.second)
            LaunchedEffect(scroll, w.id) {
                snapshotFlow {
                    val index = scroll.firstVisibleItemIndex
                    val item = scroll.layoutInfo.visibleItemsInfo.firstOrNull { it.index == index }
                    (item?.key as? String)?.let { it to scroll.firstVisibleItemScrollOffset }
                }.collect { row ->
                    if (row != null) {
                        session.listPositions[w.id] = row
                        if (w.handles("visible")) session.send(w.id, "visible", row.first)
                    }
                }
            }
            LaunchedEffect(w.attr("scroll"), count) {
                val key = w.attr("scroll") ?: return@LaunchedEffect
                val index = (0 until count).firstOrNull { rowKey(it) == key } ?: return@LaunchedEffect
                scroll.animateScrollToItem(index)
            }
            LazyColumn(if (given) Modifier.fillMaxSize() else Modifier.fillMaxWidth(), state = scroll, contentPadding = style.padding) {
                items(count, key = { rowKey(it) }) { index ->
                    val node = if (live == null) items[index].node
                        else requireNotNull(live.slots[index].node.collectAsState().value)
                    val href = (node as? ResolvedNode.Widget)?.takeIf { it.widget == "Row" }?.attr("href")
                    var row = Modifier.fillMaxWidth()
                    if (href != null) row = row.clickable(role = Role.Button) { app.open(href, session) }
                    Column(Modifier.animateItem()) {
                        Box(row.heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 8.dp), contentAlignment = Alignment.CenterStart, propagateMinConstraints = true) {
                            CompositionLocalProvider(LocalVertical provides true, LocalInList provides (href != null)) {
                                NodeView(node)
                            }
                        }
                        if (index < count - 1) HorizontalDivider(Modifier.padding(start = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
                    }
                }
            }
        }
    }
}

@Composable
private fun ScrollWidget(w: ResolvedNode.Widget) {
    val style = Style(w)
    val align = style.word("align") ?: "stretch"
    if (w.has("horizontal")) {
        androidx.compose.foundation.layout.Row(Modifier.styled(style).horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(style.gap)) {
            CompositionLocalProvider(LocalVertical provides false) { Nodes(w.children) }
        }
        return
    }
    // Padding sits inside the scrolling area, and `align` places the children.
    val session = LocalSession.current
    val scroll = rememberScrollState()
    val modifier = Modifier.styled(style.without("padding", "align"), growsByDefault = true).boundedHeight().verticalScroll(scroll)
    LaunchedEffect(scroll.value, scroll.maxValue) {
        val atEnd = scroll.maxValue == 0 || scroll.value >= scroll.maxValue - 8
        if (w.handles("end")) session.send(w.id, "end", if (atEnd) "true" else "false")
        if (w.handles("visible")) session.send(w.id, "visible", if (atEnd) "end" else "")
    }
    LaunchedEffect(w.attr("scroll")) {
        val key = w.attr("scroll") ?: return@LaunchedEffect
        if (key == "end" || key.startsWith("end:")) scroll.animateScrollTo(scroll.maxValue)
    }
    WithText(style) {
        Box(modifier) {
            Flex(vertical = true, gap = style.gap, align = align, justify = "start", modifier = Modifier.fillMaxWidth().padding(style.padding)) {
                CompositionLocalProvider(LocalVertical provides true, LocalInList provides false) {
                    Nodes(w.children)
                }
            }
        }
    }
}

/** The platform grants temporary access to one user-selected document. No storage permissions. */
@Composable
private fun FilePickerWidget(w: ResolvedNode.Widget) {
    val resolver = LocalContext.current.contentResolver
    val app = LocalApp.current
    val session = LocalSession.current
    val scope = rememberCoroutineScope()
    val posting = LocalPosting.current
    val accept = if (w.widget == "FilePicker") w.attr("accept") ?: "*/*" else "image/*"
    val streaming = w.has("stream")
    val limit = w.attr("maxBytes")?.toIntOrNull()?.coerceIn(1, if (streaming) 268435456 else 16777216) ?: 1024 * 1024
    val owner = app.client.tokens.token
    val selection = remember(owner, w.id, limit, accept) { UploadState(limit) }
    var status by remember(selection) { mutableStateOf("") }
    var picking by remember(selection) { mutableStateOf(false) }
    var attached by remember(selection) { mutableStateOf(true) }
    val context = LocalContext.current
    var capture by remember(selection) { mutableStateOf<java.io.File?>(null) }
    var transfer by remember(selection) { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    var cameraJob by remember(selection) { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    fun clearCapture() {
        capture?.delete()
        capture = null
    }
    DisposableEffect(selection) {
        onDispose {
            attached = false
            transfer?.cancel()
            cameraJob?.cancel()
            clearCapture()
        }
    }
    fun current() = attached && app.view.value.stack.lastOrNull() === session && owner == app.client.tokens.token
    fun report() {
        status = if (!w.has("action") && selection.status == "uploaded") "saved" else selection.status
        if (current()) session.send(w.id, "status", status)
    }
    fun submit() {
        report()
        val file = selection.file ?: return
        if (!current()) return
        if (w.has("collection")) {
            transfer = scope.launch {
                try {
                    selection.finish(session.capture(file,w))
                    report()
                } finally { transfer=null }
            }
            return
        }
        if (!w.has("action")) {
            val id = session.stage(w.attr("name") ?: "file", file, w.attr("file"))
            if (id != null) {
                session.send(w.id, "file", id)
                selection.finish(true)
            } else selection.finish(false)
            report()
            return
        }
        val uploading = app.upload(w, file, session) {
            selection.finish(it)
            report()
        }
        if (w.widget == "Camera") cameraJob = uploading
    }
    fun selected(uri: Uri?) {
        if (!picking || !current()) return
        if (uri == null) {
            picking = false
            selection.cancel()
            report()
        } else if (streaming) {
            fun update(next: String) {
                status = next
                if (current()) session.send(w.id, "status", next)
            }
            update("uploading")
            transfer = scope.launch {
                try {
                    val file = withContext(Dispatchers.IO) {
                        require(uri.scheme == "content")
                        val mime = resolver.getType(uri) ?: "application/octet-stream"
                        require(accept == "*/*" || (accept == "image/*" && mime.startsWith("image/")))
                        val meta = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use {
                            if (it.moveToFirst()) it.getString(0) to (if (it.isNull(1)) null else it.getLong(1)) else null
                        }
                        StreamingFile(meta?.first ?: "upload", mime, meta?.second) { requireNotNull(resolver.openInputStream(uri)) }
                    }
                    if (!current()) return@launch
                    update(app.client.streamUpload(w, file) { fraction ->
                        launch {
                            if (current() && status == "uploading") session.send(w.id, "progress", fraction.toString())
                        }
                    })
                    if (status == "uploaded" && current()) session.send(w.id, "progress", "1")
                } catch (e: CancellationException) {
                    update("cancelled")
                    throw e
                } catch (_: Exception) {
                    update("failed")
                } finally {
                    picking = false
                    transfer = null
                }
            }
        } else scope.launch {
            try {
                val file = withContext(Dispatchers.IO) {
                    require(uri.scheme == "content")
                    val mime = resolver.getType(uri) ?: "application/octet-stream"
                    require(accept == "*/*" || mime == accept || accept.endsWith("/*") && mime.startsWith(accept.dropLast(1)))
                    val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                        if (it.moveToFirst()) it.getString(0) else null
                    } ?: "upload"
                    val stream = requireNotNull(resolver.openInputStream(uri))
                    stream.use { readSelection(it, limit) }?.let { SelectedFile(name, mime, it) }
                }
                if (!current()) return@launch
                if (file == null) {
                    selection.tooLarge()
                    report()
                } else {
                    selection.pick(file)
                    submit()
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                selection.finish(false)
                report()
            } finally {
                picking = false
            }
        }
    }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument(), ::selected)
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia(), ::selected)
    // Grant the system camera access to one private output URI. Read encoded
    // bytes up to the limit instead of decoding an unbounded full-size bitmap.
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken ->
        val output = capture ?: return@rememberLauncherForActivityResult
        if (!taken || !current()) {
            clearCapture()
            selected(null)
        } else cameraJob = scope.launch {
            try {
                val bytes = withContext(Dispatchers.IO) {
                    output.inputStream().use { readSelection(it, limit) }
                }
                if (!current()) return@launch
                if (bytes == null) {
                    selection.tooLarge()
                    report()
                } else {
                    check(bytes.isNotEmpty())
                    selection.pick(SelectedFile("capture.jpg", "image/jpeg", bytes))
                    submit()
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                selection.finish(false)
                report()
            } finally {
                clearCapture()
                picking = false
            }
        }
    }
    val enabled = !posting && !picking && status != "uploading"
    Column(Modifier.styled(Style(w))) {
        Button(enabled = enabled, onClick = {
            picking = true
            try {
                when (w.widget) {
                    "Camera" -> {
                        val dir = java.io.File(context.cacheDir, "perk-camera")
                        dir.mkdirs()
                        dir.listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - 86400000 }
                            ?.forEach { it.delete() }
                        val output = java.io.File.createTempFile("capture-", ".jpg", dir)
                        capture = output
                        camera.launch(androidx.core.content.FileProvider.getUriForFile(
                            context, context.packageName + ".perk.camera", output))
                    }
                    "PhotoPicker" -> photos.launch(androidx.activity.result.PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                    else -> launcher.launch(arrayOf(accept))
                }
            } catch (_: Exception) {
                clearCapture()
                picking = false
                selection.finish(false)
                report()
            }
        }) { Text(w.attr("label") ?: "Select file") }
        if (transfer != null) OutlinedButton(onClick = { transfer?.cancel() }) { Text("Cancel upload") }
        when (status) {
            "uploading" -> Text("Uploading…")
            "tooLarge" -> Text("Choose a file up to $limit bytes.")
            "uploaded" -> Text("Uploaded")
            "failed" -> Text("Upload failed")
        }
        if (enabled && selection.file != null) {
            OutlinedButton(onClick = {
                selection.retry()
                submit()
            }) { Text(if (w.has("action")) "Retry upload" else "Retry") }
        }
    }
}
