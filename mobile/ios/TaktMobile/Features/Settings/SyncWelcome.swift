import TaktSync
import SwiftUI

/// The first-run invitation to make an account, shown once. It goes away for
/// good on "Not now" or on signing in; Settings → Sync is the way back.
///
/// `-syncWelcomeSeen YES` as a launch argument keeps it away, for screenshots.
/// UI tests never see it: they have no `SyncController`.
struct SyncWelcome: ViewModifier {
  @Environment(WorkspaceModel.self) private var model
  @AppStorage("syncWelcomeSeen") private var seen = false
  @State private var isShowing = false

  func body(content: Content) -> some View {
    content
      .task { await offer() }
      .fullScreenCover(isPresented: $isShowing) {
        NavigationStack {
          SyncSettingsView(isWelcome: true)
            .toolbar {
              ToolbarItem(placement: .confirmationAction) {
                Button("Not now") { finish() }
                  .accessibilityIdentifier("sync.welcomeSkip")
              }
            }
        }
        .environment(model)
        .onChange(of: SyncController.shared?.session.isSignedIn) { _, signedIn in
          if signedIn == true { finish() }
        }
        // A confirmation or reset link belongs to Settings, which needs this out of the way.
        .onOpenURL { url in
          // The app's own handler completes the sign-in.
          if SyncServer.isAuthCallback(url) { finish() }
        }
      }
  }

  private func offer() async {
    #if DEBUG
    // Scripted screenshots (`-demo`, `-open <url>`) want the screen they asked for.
    let arguments = ProcessInfo.processInfo.arguments
    if arguments.contains("-demo") || arguments.contains("-open") { return }
    #endif
    // Long enough for a launch link or shortcut to open what it came for.
    try? await Task.sleep(for: .milliseconds(600))
    guard let session = SyncController.shared?.session else { return }
    let navigation = model.navigation
    guard !navigation.isQuickAddPresented, !navigation.isSettingsPresented, navigation.joinInvite == nil else { return }
    isShowing = SyncAccountForm.shouldOfferSync(
      seen: seen, signedIn: session.isSignedIn,
      signedInBefore: session.phase == .needsSignIn || session.rememberedEmail != nil)
  }

  private func finish() {
    seen = true
    SyncController.shared?.signInError = nil
    isShowing = false
  }
}
