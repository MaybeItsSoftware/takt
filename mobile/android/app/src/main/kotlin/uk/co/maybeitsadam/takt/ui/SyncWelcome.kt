package uk.co.maybeitsadam.takt.ui

import android.content.Context
import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import uk.co.maybeitsadam.takt.app.AppContainer
import uk.co.maybeitsadam.takt.debug.DemoSeed
import uk.co.maybeitsadam.takt.settings.shouldOfferSync
import uk.co.maybeitsadam.takt.ui.components.PButton
import uk.co.maybeitsadam.takt.ui.settings.ErrorNote
import uk.co.maybeitsadam.takt.ui.settings.SignedOutSync
import uk.co.maybeitsadam.takt.ui.theme.Metrics
import uk.co.maybeitsadam.takt.ui.theme.TaktTheme

private const val WELCOME_PREFERENCES = "welcome"
private const val KEY_SYNC_SEEN = "sync_seen"

/**
 * The first-run invitation to make an account, full screen and shown once. It
 * goes away for good on "Not now", on back, or on signing in.
 */
@Composable
fun SyncWelcome(container: AppContainer, launchIntent: Intent?) {
    val context = LocalContext.current
    val preferences = remember(context) { context.getSharedPreferences(WELCOME_PREFERENCES, Context.MODE_PRIVATE) }
    var showing by rememberSaveable { mutableStateOf(false) }
    val sync = container.sync
    val credentials by sync.credentials.collectAsStateWithLifecycle()

    fun finish() {
        preferences.edit().putBoolean(KEY_SYNC_SEEN, true).apply()
        showing = false
    }

    LaunchedEffect(sync) {
        // A plain open has no action or MAIN; shortcuts, links, widgets and shares say what they want.
        val extras = listOf(DemoSeed.EXTRA_DEMO, ShellIntents.EXTRA_TAB, ShellIntents.EXTRA_TASK_ID)
        val cameForSomething = launchIntent != null &&
            ((launchIntent.action ?: Intent.ACTION_MAIN) != Intent.ACTION_MAIN || launchIntent.data != null ||
                extras.any(launchIntent::hasExtra))
        val seen = preferences.getBoolean(KEY_SYNC_SEEN, false)
        if (seen) return@LaunchedEffect
        val hadAccount = sync.hasHadAccount()
        if (shouldOfferSync(seen, signedIn = false, signedInBefore = hadAccount, launchedForSomething = cameForSomething)) {
            showing = true
        }
    }
    LaunchedEffect(showing, credentials) { if (showing && credentials != null) finish() }
    if (!showing) return

    val signingIn by sync.isSigningIn.collectAsStateWithLifecycle()
    val error by sync.signInError.collectAsStateWithLifecycle()
    Dialog(
        onDismissRequest = { sync.clearSignInError(); finish() },
        properties = DialogProperties(usePlatformDefaultWidth = false, dismissOnClickOutside = false, decorFitsSystemWindows = false),
    ) {
        // The dialog has its own window: give its system bar icons the app's appearance.
        val view = LocalView.current
        val light = TaktTheme.colors.paper.luminance() > 0.5f
        SideEffect {
            val window = (view.parent as? DialogWindowProvider)?.window ?: return@SideEffect
            WindowCompat.getInsetsController(window, view).apply {
                isAppearanceLightStatusBars = light
                isAppearanceLightNavigationBars = light
            }
        }
        Box(
            Modifier.fillMaxSize().semantics { testTagsAsResourceId = true }.background(TaktTheme.colors.paper)
                .safeDrawingPadding().imePadding().testTag("sync_welcome"),
            contentAlignment = Alignment.TopCenter,
        ) {
            Column(
                Modifier.widthIn(max = 480.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(Metrics.lg),
                verticalArrangement = Arrangement.spacedBy(Metrics.md),
            ) {
                Text("Sync your tasks", style = TaktTheme.type.title, color = TaktTheme.colors.ink, modifier = Modifier.semantics { heading() })
                Text(
                    "With an account, your tasks are the same on your phone and computer. " +
                        "Tasks already on this phone come with you. Syncing through Takt's server costs £1 a year.",
                    style = TaktTheme.type.body, color = TaktTheme.colors.mutedText,
                )
                SignedOutSync(sync, signingIn, hint = null, welcome = true)
                error?.let { ErrorNote(it, Modifier.testTag("sync_error")) }
                PButton("Not now", modifier = Modifier.fillMaxWidth().testTag("sync_welcome_skip")) {
                    sync.clearSignInError()
                    finish()
                }
            }
        }
    }
}
