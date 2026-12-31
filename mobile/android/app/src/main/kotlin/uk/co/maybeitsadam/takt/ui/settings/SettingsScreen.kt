package uk.co.maybeitsadam.takt.ui.settings

import uk.co.maybeitsadam.takt.settings.AccountMode
import uk.co.maybeitsadam.takt.settings.MIN_PASSWORD_LENGTH
import uk.co.maybeitsadam.takt.settings.accountProblem
import androidx.compose.foundation.text.KeyboardActions
import androidx.activity.compose.BackHandler
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import uk.co.maybeitsadam.takt.ui.components.CardStyle
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import java.time.Instant
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uk.co.maybeitsadam.takt.app.CelebrationStyle
import uk.co.maybeitsadam.takt.core.SyncCredentials
import uk.co.maybeitsadam.takt.core.SyncDeviceInfo
import uk.co.maybeitsadam.takt.settings.GoogleSignIn
import uk.co.maybeitsadam.takt.settings.SignedOutHint
import uk.co.maybeitsadam.takt.settings.SyncController
import uk.co.maybeitsadam.takt.settings.SyncUiState
import uk.co.maybeitsadam.takt.ui.components.Format
import uk.co.maybeitsadam.takt.ui.components.Hairline
import uk.co.maybeitsadam.takt.ui.components.IconAction
import uk.co.maybeitsadam.takt.ui.components.MicroLabel
import uk.co.maybeitsadam.takt.ui.components.MonoText
import uk.co.maybeitsadam.takt.ui.components.PButton
import uk.co.maybeitsadam.takt.ui.components.SignInWithAppleButton
import uk.co.maybeitsadam.takt.ui.components.SignInWithGoogleButton
import uk.co.maybeitsadam.takt.ui.components.TaktTopBar
import uk.co.maybeitsadam.takt.ui.inspector.SwitchRow
import uk.co.maybeitsadam.takt.ui.navigation.LocalShell
import uk.co.maybeitsadam.takt.ui.review.Segmented
import uk.co.maybeitsadam.takt.ui.theme.Metrics
import uk.co.maybeitsadam.takt.ui.theme.PIcons
import uk.co.maybeitsadam.takt.ui.theme.TaktTheme

/**
 * Settings: a short index of pages, each opening in place under the same top
 * bar, whose groups are bordered cards under micro-labels — the Mac's
 * settings window rather than one long scroll of every option.
 */
@Composable
fun SettingsScreen() {
    val shell = LocalShell.current
    val model = viewModel { SettingsViewModel(shell.container) }
    var pageName by rememberSaveable { mutableStateOf<String?>(null) }
    val page = SettingsPage.entries.firstOrNull { it.name == pageName }
    BackHandler(enabled = page != null) { pageName = null }
    Column(Modifier.fillMaxSize().background(TaktTheme.colors.paper)) {
        TaktTopBar(
            page?.title ?: "Settings",
            showHistory = false,
            navigation = {
                IconAction(Icons.AutoMirrored.Filled.ArrowBack, "Back") {
                    if (page != null) pageName = null else shell.navigator.back()
                }
            },
        )
        Hairline()
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .imePadding()
                .padding(horizontal = Metrics.lg, vertical = Metrics.lg)
                .testTag(if (page == null) "settings" else "settings_page_${page.name.lowercase()}"),
            verticalArrangement = Arrangement.spacedBy(Metrics.xl),
        ) {
            when (page) {
                null -> SettingsIndex(model, shell.container.sync) { pageName = it.name }
                SettingsPage.APPEARANCE -> {
                    ThemeSection(model)
                    TypeSection(model)
                    CardStyleSection(model)
                    CelebrationSection(model)
                }
                SettingsPage.FOCUS -> {
                    FocusSection(model)
                    ReminderSection(shell.container.reminders)
                }
                SettingsPage.SYNC -> SyncSection(shell.container.sync)
                SettingsPage.CALENDAR -> CalendarSection(shell.container.calendar)
                SettingsPage.DATA -> DataSection(model)
                SettingsPage.ABOUT -> AboutSection(model)
            }
        }
    }
}

/** The pages Settings opens onto, in the index's order. */
internal enum class SettingsPage(val title: String, val detail: String) {
    APPEARANCE("Appearance", "Theme, type, rows, completing a task"),
    FOCUS("Focus and reminders", "Focus points, reminders"),
    SYNC("Sync and account", "Signing in, devices, Takt Sync"),
    CALENDAR("Calendar", "Google Calendar, what Today shows"),
    DATA("Your data", "Export as Markdown or JSON"),
    ABOUT("About", "Version, licences"),
}

@Composable
private fun SettingsIndex(model: SettingsViewModel, sync: SyncController, open: (SettingsPage) -> Unit) {
    val themes by model.themes.collectAsStateWithLifecycle()
    val credentials by sync.credentials.collectAsStateWithLifecycle()
    val now = remember { model.versionName() }
    fun summary(page: SettingsPage): String = when (page) {
        SettingsPage.APPEARANCE -> "${themes.themeSpecification.name} · ${page.detail.substringAfter(", ")}"
        SettingsPage.SYNC -> credentials?.email?.let { "Signed in as $it" } ?: if (credentials != null) "Signed in" else "Not signed in"
        SettingsPage.ABOUT -> "Version $now"
        else -> page.detail
    }
    SettingsRows {
        SettingsPage.entries.forEachIndexed { index, page ->
            if (index > 0) Hairline(color = TaktTheme.colors.borderMuted)
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 56.dp)
                    .clickable(role = Role.Button, onClickLabel = "Open ${page.title}") { open(page) }
                    .testTag("settings_section_${page.name.lowercase()}")
                    .padding(start = Metrics.md, end = Metrics.sm, top = Metrics.sm, bottom = Metrics.sm),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(page.title, style = TaktTheme.type.body, color = TaktTheme.colors.ink)
                    Text(
                        summary(page), style = TaktTheme.type.small, color = TaktTheme.colors.mutedText,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                }
                Icon(
                    Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null,
                    tint = TaktTheme.colors.dimText, modifier = Modifier.size(20.dp),
                )
            }
        }
    }
}

@Composable
internal fun Section(title: String, footer: String? = null, content: @Composable ColumnScope.() -> Unit) {
    // A settings group: a micro-label, then its rows in one bordered card.
    Column(verticalArrangement = Arrangement.spacedBy(Metrics.sm)) {
        MicroLabel(title, color = TaktTheme.colors.dimText)
        SettingsRows(content)
        if (footer != null) Text(footer, style = TaktTheme.type.secondary, color = TaktTheme.colors.dimText)
    }
}

/** A settings group's rows, in one card: the raised fill inside a hairline at the popover radius. */
@Composable
internal fun SettingsRows(content: @Composable ColumnScope.() -> Unit) {
    val shape = TaktTheme.radii.popoverShape
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(TaktTheme.colors.raised, shape)
            .border(BorderStroke(Metrics.hairline, TaktTheme.colors.border), shape),
    ) {
        content()
    }
}

/** A radio row: a ring that fills azure when chosen. */
@Composable
internal fun ChoiceRow(title: String, selected: Boolean, detail: String? = null, tag: String = "", onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = Metrics.touchTarget)
            .clickable(role = Role.RadioButton, onClick = onClick)
            .semantics { this.selected = selected }
            .then(if (tag.isNotEmpty()) Modifier.testTag(tag) else Modifier)
            .padding(horizontal = Metrics.md, vertical = Metrics.sm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = TaktTheme.type.body, color = TaktTheme.colors.ink)
            if (detail != null) Text(detail, style = TaktTheme.type.small, color = TaktTheme.colors.mutedText)
        }
        RadioRing(selected)
    }
}

@Composable
private fun CardStyleSection(model: SettingsViewModel) {
    val style by model.cardStyle.collectAsStateWithLifecycle()
    Section("Rows", footer = "How Today and a list's outline frame their rows, on this device.") {
        CardStyle.entries.forEachIndexed { index, option ->
            if (index > 0) Hairline(color = TaktTheme.colors.borderMuted)
            ChoiceRow(option.title, option == style, detail = option.detail, tag = "settings_cards_${option.raw}") { model.setCardStyle(option) }
        }
    }
}

@Composable
private fun CelebrationSection(model: SettingsViewModel) {
    val style by model.celebration.collectAsStateWithLifecycle()
    // Each choice, and Preview, plays the chosen celebration on a sample row.
    var play by rememberSaveable { mutableStateOf(0) }
    CollapsibleSection("Completing a task", key = "celebration", summary = style.title) {
        CelebrationStyle.entries.forEachIndexed { index, option ->
            if (index > 0) Hairline(color = TaktTheme.colors.borderMuted)
            ChoiceRow(option.title, option == style, detail = option.detail, tag = "settings_celebration_${option.raw}") {
                model.setCelebration(option)
                play += 1
            }
        }
        Hairline()
        CelebrationPreview(style, play, onPreview = { play += 1 })
    }
}

@Composable
private fun FocusSection(model: SettingsViewModel) {
    val scoring by model.scoresEachFocusBlock.collectAsStateWithLifecycle()
    Section("Focus") {
        SwitchRow(
            "Focus points",
            checked = scoring,
            onCheckedChange = model::setScoresEachFocusBlock,
            detail = "Finishing a block asks how it went — a multiplier from ×1.0, nudged a tenth at a time — and " +
                "minutes times that is the block's points. Turn this off to drop scoring altogether: no question at " +
                "the end of a block, and no points anywhere.",
            modifier = Modifier.padding(horizontal = Metrics.md).testTag("settings_focus_points"),
        )
    }
}

@Composable
private fun AboutSection(model: SettingsViewModel) {
    val licences by produceState(emptyList<Pair<String, String>>()) { value = model.licences() }
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    CollapsibleSection("About", key = "about", summary = remember { model.versionName() }) {
        Row(Modifier.fillMaxWidth().heightIn(min = Metrics.touchTarget).padding(horizontal = Metrics.md), verticalAlignment = Alignment.CenterVertically) {
            Text("Version", style = TaktTheme.type.body, color = TaktTheme.colors.ink, modifier = Modifier.weight(1f))
            MonoText(remember { model.versionName() })
        }
        Hairline(color = TaktTheme.colors.borderMuted)
        Row(Modifier.fillMaxWidth().heightIn(min = Metrics.touchTarget).padding(horizontal = Metrics.md), verticalAlignment = Alignment.CenterVertically) {
            Text("Core", style = TaktTheme.type.body, color = TaktTheme.colors.ink, modifier = Modifier.weight(1f))
            MonoText(remember { model.coreVersionName() })
        }
        licences.forEach { (name, text) ->
            Hairline(color = TaktTheme.colors.borderMuted)
            ChoiceRowLike(name, if (open == name) "Hide" else "Licence") { open = if (open == name) null else name }
            if (open == name) {
                Text(
                    text, style = TaktTheme.type.monoSmall, color = TaktTheme.colors.mutedText,
                    modifier = Modifier.padding(horizontal = Metrics.md, vertical = Metrics.sm),
                )
            }
        }
    }
}

@Composable
private fun ChoiceRowLike(title: String, trailing: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = Metrics.touchTarget).clickable(onClick = onClick).padding(horizontal = Metrics.md),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, style = TaktTheme.type.body, color = TaktTheme.colors.ink, modifier = Modifier.weight(1f))
        Text(trailing, style = TaktTheme.type.small, color = TaktTheme.colors.primary)
    }
}

// region Sync

@Composable
private fun SyncSection(sync: SyncController) {
    val status by sync.status.collectAsStateWithLifecycle()
    val credentials by sync.credentials.collectAsStateWithLifecycle()
    val signingIn by sync.isSigningIn.collectAsStateWithLifecycle()
    val error by sync.signInError.collectAsStateWithLifecycle()
    val hint by sync.signedOut.collectAsStateWithLifecycle()
    val signedIn = credentials
    if (signedIn != null) SignedInSync(sync, status, signedIn) else SignedOutSync(sync, signingIn, hint)
    error?.let { ErrorNote(it, Modifier.testTag("sync_error")) }
}

@Composable
internal fun ErrorNote(message: String, modifier: Modifier = Modifier) {
    Text(
        message, style = TaktTheme.type.small, color = TaktTheme.colors.danger,
        modifier = modifier
            .fillMaxWidth()
            .background(TaktTheme.colors.danger.copy(alpha = 0.08f), Metrics.control)
            .border(BorderStroke(Metrics.hairline, TaktTheme.colors.danger.copy(alpha = 0.4f)), Metrics.control)
            .padding(Metrics.md),
    )
}

@Composable
private fun InfoNote(message: String, modifier: Modifier = Modifier) {
    Text(
        message, style = TaktTheme.type.small, color = TaktTheme.colors.ink,
        modifier = modifier
            .fillMaxWidth()
            .background(TaktTheme.colors.primary.copy(alpha = 0.08f), Metrics.control)
            .border(BorderStroke(Metrics.hairline, TaktTheme.colors.primary.copy(alpha = 0.4f)), Metrics.control)
            .padding(Metrics.md),
    )
}

@Composable
private fun InfoRow(title: String, modifier: Modifier = Modifier, value: @Composable () -> Unit) {
    Row(
        modifier.fillMaxWidth().heightIn(min = Metrics.touchTarget).padding(horizontal = Metrics.md, vertical = Metrics.sm),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Metrics.md),
    ) {
        Text(title, style = TaktTheme.type.body, color = TaktTheme.colors.ink, modifier = Modifier.weight(1f))
        value()
    }
}

@Composable
private fun SignedInSync(sync: SyncController, status: SyncUiState, credentials: SyncCredentials) {
    val scope = rememberCoroutineScope()
    val account by sync.account.collectAsStateWithLifecycle()
    val choosingPassword by sync.choosingPassword.collectAsStateWithLifecycle()
    var now by remember { mutableStateOf(Instant.now()) }
    var confirmSignOut by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var changingPassword by remember { mutableStateOf(false) }
    var accountError by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { while (true) { delay(30_000); now = Instant.now() } }
    LaunchedEffect(credentials.deviceId) { accountError = sync.refreshAccount() }
    val email = account?.email ?: credentials.email

    Section("Sync") {
        InfoRow("Signed in as") {
            Text(
                email ?: "this device's account", style = TaktTheme.type.small, color = TaktTheme.colors.mutedText,
                modifier = Modifier.weight(2f, fill = false).testTag("sync_email"),
            )
        }
        Hairline(color = TaktTheme.colors.borderMuted)
        InfoRow("Status") {
            Text(
                SyncStatusText.describe(status, now),
                style = TaktTheme.type.small,
                color = if (status is SyncUiState.Failed || status is SyncUiState.SessionExpired) TaktTheme.colors.danger else TaktTheme.colors.mutedText,
                modifier = Modifier.weight(2f, fill = false).testTag("sync_status"),
            )
        }
        if (credentials.serverURL.trimEnd('/') != SyncController.defaultServer.trimEnd('/')) {
            Hairline(color = TaktTheme.colors.borderMuted)
            InfoRow("Server") { MonoText(SyncController.hostOf(credentials.serverURL)) }
        }
        val endpoints by sync.endpoints.collectAsStateWithLifecycle()
        if (!endpoints.usesAccountsOf(SyncController.hostedEndpoints)) {
            Hairline(color = TaktTheme.colors.borderMuted)
            InfoRow("Accounts") { MonoText(SyncController.hostOf(endpoints.supabaseURL)) }
        }
        Hairline(color = TaktTheme.colors.borderMuted)
        Row(Modifier.padding(Metrics.md), horizontalArrangement = Arrangement.spacedBy(Metrics.sm)) {
            PButton("Sync now", icon = PIcons.Sync, enabled = status != SyncUiState.Syncing, modifier = Modifier.testTag("sync_now")) { sync.syncNow() }
            PButton("Sign out", modifier = Modifier.testTag("sync_sign_out")) { confirmSignOut = true }
        }
    }

    // On Takt's own server the purchase is always offered, charging or not, so
    // it can be bought (and found by review) before it's required.
    val onHostedServer = android.net.Uri.parse(credentials.serverURL).host == HOSTED_SYNC_HOST
    if (account?.subscription?.required == true || status == SyncUiState.NeedsSubscription || onHostedServer) {
        TaktSyncSection(sync, account?.subscription, credentials)
    }

    val devices = account?.devices.orEmpty()
    CollapsibleSection(
        "Devices",
        key = "devices",
        summary = if (devices.isEmpty()) null else "${devices.size}",
        footer = "Every device signed in to this account. To add one, sign in on it with the same account.",
    ) {
        when {
            devices.isNotEmpty() -> devices.forEachIndexed { index, device ->
                if (index > 0) Hairline(color = TaktTheme.colors.borderMuted)
                DeviceRow(device, now)
            }
            accountError != null -> Column(Modifier.padding(Metrics.md), verticalArrangement = Arrangement.spacedBy(Metrics.sm)) {
                Text(accountError!!, style = TaktTheme.type.small, color = TaktTheme.colors.danger)
                PButton("Try again") { scope.launch { accountError = sync.refreshAccount() } }
            }
            else -> Text("Loading…", style = TaktTheme.type.small, color = TaktTheme.colors.mutedText, modifier = Modifier.padding(Metrics.md))
        }
    }

    Section("Account", footer = "Deleting the account removes it and everything it synced from the server. Each device keeps its own copy of your tasks.") {
        Row(Modifier.padding(Metrics.md), horizontalArrangement = Arrangement.spacedBy(Metrics.sm)) {
            PButton("Change password", modifier = Modifier.testTag("sync_change_password")) { changingPassword = true }
            PButton("Delete account", destructive = true, modifier = Modifier.testTag("sync_delete_account")) { deleting = true }
        }
    }

    if (confirmSignOut) {
        AlertDialog(
            onDismissRequest = { confirmSignOut = false },
            containerColor = TaktTheme.colors.raised,
            tonalElevation = 0.dp,
            shape = Metrics.card,
            title = { Text("Sign out of sync?", style = TaktTheme.type.heading, color = TaktTheme.colors.ink) },
            text = { Text("Your tasks stay on this device. They stop syncing until you sign in again.", style = TaktTheme.type.body, color = TaktTheme.colors.mutedText) },
            confirmButton = {
                TextButton(onClick = { confirmSignOut = false; sync.signOut() }, modifier = Modifier.testTag("sync_sign_out_confirm")) {
                    Text("Sign out", color = TaktTheme.colors.danger)
                }
            },
            dismissButton = { TextButton(onClick = { confirmSignOut = false }) { Text("Cancel", color = TaktTheme.colors.ink) } },
        )
    }
    if (deleting) DeleteAccountDialog(sync, email) { deleting = false }
    if (changingPassword || choosingPassword) {
        NewPasswordDialog(sync, recovering = choosingPassword) {
            changingPassword = false
            sync.dismissChoosingPassword()
        }
    }
}

@Composable
private fun DeviceRow(device: SyncDeviceInfo, now: Instant) {
    val seen = device.lastSeenAt?.let(SyncController::parseExpiry)
    val detail = buildList {
        device.platform?.takeIf { it.isNotBlank() }?.let { add(platformName(it)) }
        when {
            device.current -> add("this device")
            seen != null && now.epochSecond - seen.epochSecond < 120 -> add("seen just now")
            seen != null -> add("last seen ${Format.day(seen)}, ${Format.time(seen)}")
        }
    }.joinToString(" · ")
    Column(
        Modifier.fillMaxWidth().heightIn(min = Metrics.touchTarget).padding(horizontal = Metrics.md, vertical = Metrics.sm).testTag("sync_device"),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(device.name?.takeIf { it.isNotBlank() } ?: "Unnamed device", style = TaktTheme.type.body, color = TaktTheme.colors.ink)
        if (detail.isNotEmpty()) Text(detail, style = TaktTheme.type.small, color = TaktTheme.colors.mutedText)
    }
}

private fun platformName(platform: String): String = when (platform.lowercase()) {
    "ios" -> "iPhone"
    "android" -> "Android"
    "macos", "mac" -> "Mac"
    else -> platform
}

@Composable
private fun DeleteAccountDialog(sync: SyncController, email: String?, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var working by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = { if (!working) onDismiss() },
        containerColor = TaktTheme.colors.raised,
        tonalElevation = 0.dp,
        shape = Metrics.card,
        title = { Text("Delete your account?", style = TaktTheme.type.heading, color = TaktTheme.colors.ink) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Metrics.sm)) {
                Text(
                    "This removes ${email ?: "the account"} and everything it synced from the server, and signs out every device. " +
                        "Each device keeps its own copy of your tasks. This can't be undone.",
                    style = TaktTheme.type.body, color = TaktTheme.colors.mutedText,
                )
                error?.let { Text(it, style = TaktTheme.type.small, color = TaktTheme.colors.danger) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !working,
                onClick = {
                    scope.launch {
                        working = true
                        error = sync.deleteAccount()
                        working = false
                        if (error == null) onDismiss()
                    }
                },
                modifier = Modifier.testTag("sync_delete_confirm"),
            ) { Text(if (working) "Deleting…" else "Delete account", color = TaktTheme.colors.danger) }
        },
        dismissButton = { TextButton(enabled = !working, onClick = onDismiss) { Text("Cancel", color = TaktTheme.colors.ink) } },
    )
}

@Composable
private fun NewPasswordDialog(sync: SyncController, recovering: Boolean, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var password by remember { mutableStateOf("") }
    var working by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = { if (!working) onDismiss() },
        containerColor = TaktTheme.colors.raised,
        tonalElevation = 0.dp,
        shape = Metrics.card,
        title = {
            Text(if (recovering) "Choose a new password" else "Change password", style = TaktTheme.type.heading, color = TaktTheme.colors.ink)
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Metrics.sm)) {
                Text(
                    "You'll sign in with it on your other devices. It needs at least 8 characters.",
                    style = TaktTheme.type.body, color = TaktTheme.colors.mutedText,
                )
                Field(
                    password, { password = it; error = null }, "New password", Modifier.testTag("sync_new_password"),
                    KeyboardType.Password, secret = true, autofill = ContentType.NewPassword,
                )
                error?.let { Text(it, style = TaktTheme.type.small, color = TaktTheme.colors.danger) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !working && password.isNotEmpty(),
                onClick = {
                    scope.launch {
                        working = true
                        error = sync.setPassword(password)
                        working = false
                        if (error == null) onDismiss()
                    }
                },
                modifier = Modifier.testTag("sync_new_password_save"),
            ) { Text(if (working) "Saving…" else "Save", color = TaktTheme.colors.primary) }
        },
        dismissButton = { TextButton(enabled = !working, onClick = onDismiss) { Text("Not now", color = TaktTheme.colors.ink) } },
    )
}

@Composable
internal fun SignedOutSync(sync: SyncController, signingIn: Boolean, hint: SignedOutHint?, welcome: Boolean = false) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var email by rememberSaveable(hint?.email) { mutableStateOf(hint?.email.orEmpty()) }
    var password by rememberSaveable { mutableStateOf("") }
    // "Use a different server": blank fields are Takt's own (SyncEndpoints.resolve).
    val endpoints by sync.endpoints.collectAsStateWithLifecycle()
    val hosted = SyncController.hostedEndpoints
    val ownServer = endpoints.serverURL.takeIf { it != hosted.serverURL }.orEmpty()
    val ownAccounts = !endpoints.usesAccountsOf(hosted)
    var server by rememberSaveable(endpoints) { mutableStateOf(ownServer) }
    var supabaseUrl by rememberSaveable(endpoints) { mutableStateOf(if (ownAccounts) endpoints.supabaseURL else "") }
    var supabaseKey by rememberSaveable(endpoints) { mutableStateOf(if (ownAccounts) endpoints.supabaseKey else "") }
    var otherServer by rememberSaveable(endpoints) { mutableStateOf(endpoints != hosted) }
    val requestingReset by sync.isRequestingReset.collectAsStateWithLifecycle()
    val notice by sync.notice.collectAsStateWithLifecycle()
    val ready = !signingIn && email.isNotBlank() && password.isNotEmpty()
    // Switches to the chosen endpoints (signing out of others first) and answers the server, or null.
    suspend fun target(): String? =
        if (otherServer) sync.useEndpoints(server, supabaseUrl, supabaseKey) else sync.useEndpoints("", "", "")
    // Someone who has signed in here before is signing in again; anyone else is most likely new.
    var mode by rememberSaveable(hint?.email) { mutableStateOf(if (hint == null) AccountMode.CREATE else AccountMode.SIGN_IN) }
    var problem by remember { mutableStateOf<String?>(null) }
    var showPassword by rememberSaveable { mutableStateOf(false) }
    fun submit() {
        if (!ready) return
        problem = accountProblem(mode, email, password)
        if (problem != null) return
        scope.launch {
            val target = target() ?: return@launch
            if (mode == AccountMode.CREATE) sync.signUp(target, email, password)
            else if (sync.signIn(target, email, password)) password = ""
        }
    }
    // Google's client id belongs to Takt's project; a self-hosted one signs in with email or Apple.
    val googleAvailable = GoogleSignIn.isConfigured && !(otherServer && (supabaseUrl.isNotBlank() || supabaseKey.isNotBlank()))

    val footer = if (welcome) null else "One account keeps your tasks the same on every device. Syncing through Takt's server costs £1 a year."
    val rows: @Composable ColumnScope.() -> Unit = rows@{
        if (hint?.expired == true) {
            Text(
                "Signed out. Sign in again to keep syncing.", style = TaktTheme.type.small, color = TaktTheme.colors.danger,
                modifier = Modifier.padding(start = Metrics.md, end = Metrics.md, top = Metrics.md).testTag("sync_status"),
            )
        }
        Column(Modifier.padding(Metrics.md), verticalArrangement = Arrangement.spacedBy(Metrics.sm)) {
            if (googleAvailable) {
                SignInWithGoogleButton(Modifier.fillMaxWidth().testTag("sync_google"), enabled = !signingIn) {
                    scope.launch { val target = target() ?: return@launch; sync.signInWithGoogle(context, target) }
                }
            }
            SignInWithAppleButton(Modifier.fillMaxWidth().testTag("sync_apple"), enabled = !signingIn) {
                scope.launch { val target = target() ?: return@launch; sync.signInWithApple(target) }
            }
        }
        Hairline(color = TaktTheme.colors.borderMuted)
        Column(Modifier.padding(Metrics.md), verticalArrangement = Arrangement.spacedBy(Metrics.sm)) {
            Segmented(
                options = AccountMode.entries,
                selected = mode,
                label = { if (it == AccountMode.CREATE) "Create account" else "Sign in" },
                tag = { if (it == AccountMode.CREATE) "sync_mode_create" else "sync_mode_sign_in" },
            ) { mode = it; problem = null; sync.clearSignInError() }
            Field(
                email, { email = it; problem = null; sync.clearSignInError() }, "Email", Modifier.testTag("sync_email_field"),
                KeyboardType.Email, autofill = ContentType.EmailAddress + ContentType.Username, imeAction = ImeAction.Next,
            )
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Metrics.sm)) {
                Field(
                    password, { password = it; problem = null; sync.clearSignInError() }, "Password",
                    Modifier.weight(1f).testTag("sync_password_field"),
                    KeyboardType.Password, secret = !showPassword,
                    autofill = if (mode == AccountMode.CREATE) ContentType.NewPassword else ContentType.Password,
                    imeAction = ImeAction.Done, onDone = ::submit,
                )
                PButton(if (showPassword) "Hide" else "Show", modifier = Modifier.testTag("sync_show_password")) {
                    showPassword = !showPassword
                }
            }
            if (mode == AccountMode.CREATE) {
                Text("At least $MIN_PASSWORD_LENGTH characters.", style = TaktTheme.type.small, color = TaktTheme.colors.mutedText)
            }
            problem?.let { ErrorNote(it, Modifier.testTag("sync_problem")) }
            PButton(
                when {
                    signingIn -> if (mode == AccountMode.CREATE) "Creating account…" else "Signing in…"
                    mode == AccountMode.CREATE -> "Create account"
                    else -> "Sign in"
                },
                primary = true, enabled = ready,
                modifier = Modifier.fillMaxWidth().testTag(if (mode == AccountMode.CREATE) "sync_sign_up" else "sync_sign_in"),
                onClick = ::submit,
            )
            if (mode == AccountMode.SIGN_IN) {
                PButton(
                    if (requestingReset) "Sending link…" else "Forgot password?",
                    enabled = !signingIn && !requestingReset, modifier = Modifier.testTag("sync_forgot_password"),
                ) { scope.launch { val target = target() ?: return@launch; sync.requestPasswordReset(target, email) } }
            }
            notice?.let { InfoNote(it, Modifier.testTag("sync_notice")) }
        }
        // The first-run screen is for Takt's own server; a self-hoster finds it in Settings.
        if (welcome) return@rows
        Hairline(color = TaktTheme.colors.borderMuted)
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = Metrics.touchTarget)
                .clickable(role = Role.Button) { otherServer = !otherServer }
                .padding(horizontal = Metrics.md)
                .testTag("sync_other_server"),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Use a different server", style = TaktTheme.type.body, color = TaktTheme.colors.ink, modifier = Modifier.weight(1f))
            Icon(
                Icons.Filled.KeyboardArrowDown, contentDescription = null, tint = TaktTheme.colors.mutedText,
                modifier = Modifier.size(20.dp).rotate(if (otherServer) 180f else 0f),
            )
        }
        if (otherServer) {
            Column(
                Modifier.padding(start = Metrics.md, end = Metrics.md, bottom = Metrics.md),
                verticalArrangement = Arrangement.spacedBy(Metrics.sm),
            ) {
                Field(
                    server, { server = it; sync.clearSignInError() }, "Sync server (${SyncController.hostOf(hosted.serverURL)})",
                    Modifier.testTag("sync_server_field"), KeyboardType.Uri,
                )
                Field(
                    supabaseUrl, { supabaseUrl = it; sync.clearSignInError() }, "Auth server URL (https://auth.example.com)",
                    Modifier.testTag("sync_supabase_url_field"), KeyboardType.Uri,
                )
                Field(
                    supabaseKey, { supabaseKey = it; sync.clearSignInError() }, "API key (optional for self-hosted GoTrue)",
                    Modifier.testTag("sync_supabase_key_field"), KeyboardType.Ascii,
                )
                Text(
                    "For a server you run yourself, and the auth server it trusts for accounts. " +
                        "Leave a field blank to use Takt's (or leave the API key blank if your auth server doesn't need one). Changing them signs this device out.",
                    style = TaktTheme.type.small, color = TaktTheme.colors.mutedText,
                )
                PButton("Check", enabled = !signingIn, modifier = Modifier.testTag("sync_check_server")) {
                    scope.launch { sync.checkEndpoints(server, supabaseUrl, supabaseKey) }
                }
            }
        }
    }
    if (welcome) SettingsRows(rows) else Section("Account", footer = footer, content = rows)
}

@Composable
private fun Field(
    value: String,
    onChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    keyboard: KeyboardType = KeyboardType.Text,
    secret: Boolean = false,
    autofill: ContentType? = null,
    imeAction: ImeAction = ImeAction.Default,
    onDone: (() -> Unit)? = null,
) {
    val colors = TaktTheme.colors
    BasicTextField(
        value = value,
        onValueChange = onChange,
        singleLine = true,
        textStyle = TaktTheme.type.field.copy(color = colors.ink),
        cursorBrush = SolidColor(colors.primary),
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(
            keyboardType = keyboard,
            autoCorrectEnabled = false,
            capitalization = KeyboardCapitalization.None,
            imeAction = imeAction,
        ),
        keyboardActions = if (onDone != null) KeyboardActions(onDone = { onDone() }) else KeyboardActions.Default,
        modifier = modifier.fillMaxWidth().semantics {
            contentDescription = placeholder
            if (autofill != null) contentType = autofill
        },
        decorationBox = { inner ->
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = Metrics.touchTarget)
                    .background(colors.paper, Metrics.control)
                    .border(BorderStroke(Metrics.hairline, colors.inputBorder), Metrics.control)
                    .padding(horizontal = Metrics.md),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (value.isEmpty()) Text(placeholder, style = TaktTheme.type.field, color = colors.dimText)
                inner()
            }
        },
    )
}

// endregion

/**
 * Takt Sync on Takt's hosted server: whether this account has it, and the
 * £1-a-year purchase. A self-hosted server never asks, and never shows it.
 */
/** Takt's hosted sync server, where Takt Sync is sold. */
private const val HOSTED_SYNC_HOST = "api.takt.maybeitssoftware.co.uk"

@Composable
private fun TaktSyncSection(sync: SyncController, subscription: uk.co.maybeitsadam.takt.core.SyncSubscription?, credentials: SyncCredentials) {
    val container = uk.co.maybeitsadam.takt.ui.navigation.LocalShell.current.container
    val purchase = container.syncPurchase
    val state by purchase.state.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val context = androidx.compose.ui.platform.LocalContext.current
    LaunchedEffect(credentials.accountId) { purchase.prepare(credentials.accountId) }
    val active = subscription?.active == true || state.active
    // After a purchase the server hears from RevenueCat within seconds: ask it again, then sync.
    val refreshed: suspend () -> Unit = {
        delay(2_000)
        sync.refreshAccount()
        sync.syncNow()
    }
    Section(
        "Takt Sync",
        footer = "Syncing through Takt's server costs £1 a year, and one purchase covers every device on this account. " +
            "The server is open source: host it yourself and sync is free, with every feature.",
    ) {
        InfoRow("Takt Sync") {
            val until = subscription?.expiresAt?.let(SyncController::parseExpiry)
            Text(
                when {
                    subscription?.comp == true -> "Included"
                    !active -> "Not subscribed"
                    until != null -> "Until ${Format.day(until)}"
                    else -> "Active"
                },
                style = TaktTheme.type.small, color = TaktTheme.colors.mutedText,
                modifier = Modifier.testTag("sync_subscription"),
            )
        }
        Hairline(color = TaktTheme.colors.borderMuted)
        if (!purchase.isAvailable) {
            Text(
                "Purchases aren't available in this build.", style = TaktTheme.type.small, color = TaktTheme.colors.mutedText,
                modifier = Modifier.padding(Metrics.md),
            )
        } else {
            Row(Modifier.padding(Metrics.md), horizontalArrangement = Arrangement.spacedBy(Metrics.sm)) {
                if (!active) {
                    PButton(
                        "Subscribe — ${state.price ?: "£1"} a year", primary = true, enabled = !state.working && state.price != null,
                        modifier = Modifier.testTag("sync_subscribe"),
                    ) {
                        val activity = context.findActivity() ?: return@PButton
                        scope.launch { purchase.subscribe(activity, refreshed) }
                    }
                }
                PButton("Restore purchases", enabled = !state.working) { scope.launch { purchase.restore(refreshed) } }
            }
        }
        state.problem?.let {
            Text(it, style = TaktTheme.type.small, color = TaktTheme.colors.danger, modifier = Modifier.padding(horizontal = Metrics.md).padding(bottom = Metrics.md))
        }
        // Play's subscriptions policy: the renewal terms, how to cancel, and the policy, beside the purchase.
        if (purchase.isAvailable) {
            Text(
                "Takt Sync renews automatically each year until you cancel. Cancel any time in Google Play → " +
                    "Payments & subscriptions → Subscriptions.",
                style = TaktTheme.type.small, color = TaktTheme.colors.mutedText,
                modifier = Modifier.padding(horizontal = Metrics.md),
            )
            Row(Modifier.padding(Metrics.md), horizontalArrangement = Arrangement.spacedBy(Metrics.md)) {
                SubscriptionLink("Manage subscription", "https://play.google.com/store/account/subscriptions?package=${context.packageName}")
                SubscriptionLink("Privacy Policy", "https://takt.maybeitssoftware.co.uk/privacy/")
            }
        }
    }
}

@Composable
private fun SubscriptionLink(label: String, url: String) {
    val context = LocalContext.current
    Text(
        label, style = TaktTheme.type.small.copy(textDecoration = androidx.compose.ui.text.style.TextDecoration.Underline),
        color = TaktTheme.colors.ink,
        modifier = Modifier.clickable {
            context.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url)))
        },
    )
}

private tailrec fun android.content.Context.findActivity(): android.app.Activity? = when (this) {
    is android.app.Activity -> this
    is android.content.ContextWrapper -> baseContext.findActivity()
    else -> null
}
