import AuthenticationServices
import TaktSync
import SwiftUI

/// Signing in to sync, and the state of sync once signed in.
///
/// Signed out: Sign in with Apple (the native sheet), Google (Supabase's web
/// flow), or an email and password to sign in or make an account. All three
/// are Supabase accounts. Signed in: the account, the status, Sync now, the
/// account's devices, signing out, and deleting the account — which the App
/// Store requires be possible in the app (5.1.1(v)). The server is
/// Takt's unless "Use a different server" says otherwise.
struct SyncSettingsView: View {
  @Environment(\.theme) private var theme
  /// The first-run screen (`SyncWelcome`): the same form, without what only Settings needs.
  var isWelcome = false
  var body: some View {
    Group {
      if let controller = SyncController.shared {
        SyncSettingsForm(controller: controller, isWelcome: isWelcome)
      } else {
        EmptyState(title: "Sync is off", message: "Sync isn't available in this build.", systemImage: "icloud.slash")
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .background(theme.paper)
      }
    }
    .navigationTitle(isWelcome ? "Sync your tasks" : "Sync")
    .navigationBarTitleDisplayMode(isWelcome ? .large : .inline)
  }
}

private struct SyncSettingsForm: View {
  @Environment(\.theme) private var theme
  @Environment(\.colorScheme) private var colorScheme
  @Bindable var controller: SyncController
  let isWelcome: Bool
  @State private var mode = SyncAccountForm.Mode.create
  @State private var formProblem: String?
  @State private var showsPassword = false
  @State private var email = ""
  @State private var password = ""
  @State private var newPassword = ""
  @State private var serverURL = SyncServer.defaultURL.absoluteString
  @State private var usesOtherServer = false
  @State private var isConfirmingSignOut = false
  @State private var isConfirmingDelete = false
  /// Apple's sheet didn't answer with a code, and why: offers deleting without it.
  @State private var isOfferingDeleteWithoutApple = false
  @State private var appleProblem = ""
  /// The nonce whose hash went into the Apple request, kept for Supabase.
  @State private var appleNonce = ""
  /// What "Forgot password?" or "Create account" sent.
  @State private var notice: String?

  private var session: SyncSession { controller.session }

  var body: some View {
    List {
      // First, so a refused password says so without scrolling.
      if let error = controller.signInError {
        Section {
          Label(error, systemImage: "exclamationmark.triangle")
            .font(theme.type.caption)
            .foregroundStyle(theme.danger)
            .accessibilityIdentifier("sync.signInError")
        }
        .listRowBackground(theme.danger.opacity(0.08))
      }
      if session.isSignedIn {
        signedIn
      } else {
        signedOut
        #if DEBUG
        // `-previewTaktSync YES` shows the purchase signed out, for App Review's screenshot.
        if UserDefaults.standard.bool(forKey: "previewTaktSync") {
          TaktSyncSection(theme: theme, controller: controller)
        }
        #endif
      }
    }
    .macSettingsList()
    .background(theme.paper)
    .font(theme.type.body)
    .disabled(controller.isSigningIn)
    .overlay {
      if controller.isSigningIn {
        ProgressView("Signing in…").padding(theme.space.lg)
          .background(theme.raised, in: RoundedRectangle(cornerRadius: theme.radius.panel))
          .overlay(RoundedRectangle(cornerRadius: theme.radius.panel).strokeBorder(theme.border, lineWidth: theme.stroke))
      }
    }
    // On the list, not the delete row, which goes when the account does.
    .alert("Delete without Apple?", isPresented: $isOfferingDeleteWithoutApple) {
      Button("Delete anyway", role: .destructive) { Task { await controller.deleteAccount() } }
        .accessibilityIdentifier("sync.deleteWithoutApple")
      Button("Cancel", role: .cancel) {}
    } message: {
      Text("\(appleProblem) Your account can still be deleted, but you would remove Takt from your Apple Account yourself.")
    }
    .alert("Account deleted", isPresented: $controller.needsAppleRemoval) {
      Button("OK") {}
    } message: {
      Text(
        "Takt is still listed in your Apple Account. To remove it, open the Settings app, tap your name, "
          + "then Sign in with Apple, and choose Takt."
      )
    }
  }

  // MARK: - Signed in

  @ViewBuilder
  private var signedIn: some View {
    Section {
      LabeledContent("Signed in as") {
        Text(session.email ?? "This account").foregroundStyle(theme.muted).textSelection(.enabled)
      }
      TimelineView(.periodic(from: .now, by: 30)) { context in
        LabeledContent("Status") {
          Label(SyncPhaseText.describe(session.phase, now: context.date), systemImage: SyncPhaseText.symbol(session.phase))
            .foregroundStyle(SyncPhaseText.isProblem(session.phase) ? theme.danger : theme.ink)
        }
      }
      if let server = session.credentials?.serverURL, server != SyncServer.defaultURL {
        LabeledContent("Server") {
          Text(server.host() ?? server.absoluteString).font(theme.type.numeral).foregroundStyle(theme.muted)
        }
      }
      Button {
        Task { await controller.syncNow() }
      } label: {
        Label("Sync now", systemImage: "arrow.triangle.2.circlepath")
      }
      .disabled(session.phase == .syncing)
      .accessibilityIdentifier("sync.now")
    } header: {
      header("Account")
    }
    .settingsRows()
    .task(id: session.credentials?.accountId) {
      try? await session.refreshAccount()
    }

    // On Takt's own server the purchase is always offered, charging or not, so
    // it can be bought (and found by App Review) before it's required.
    if showsTaktSync {
      TaktSyncSection(theme: theme, controller: controller)
    }

    if session.needsNewPassword {
      Section {
        SecureField("New password", text: $newPassword)
          .textContentType(.newPassword)
          .accessibilityIdentifier("sync.newPassword")
        Button("Save password") {
          Task {
            if await controller.setNewPassword(newPassword) {
              newPassword = ""
              notice = "Password changed."
            }
          }
        }
        .disabled(newPassword.isEmpty)
        Button("Not now") { session.skipNewPassword() }
          .foregroundStyle(theme.muted)
      } header: {
        header("Choose a new password")
      } footer: {
        Text("You signed in from a password-reset email. Set the password to use from now on.")
          .font(theme.type.footnote).foregroundStyle(theme.muted)
      }
      .settingsRows()
    }

    Section {
      if let devices = session.account?.devices {
        ForEach(devices) { device in
          VStack(alignment: .leading, spacing: 2) {
            HStack {
              Text(device.displayName)
              Spacer()
              if device.current {
                Text("This device").font(theme.type.caption).foregroundStyle(theme.muted)
              }
            }
            Group {
              if let seen = device.lastSeenDate {
                Text("\(device.platformName) · seen \(seen, format: .relative(presentation: .named))")
              } else {
                Text(device.platformName)
              }
            }
            .font(theme.type.caption)
            .foregroundStyle(theme.muted)
          }
        }
      } else {
        Text("Loading…").foregroundStyle(theme.muted)
      }
    } header: {
      header("Devices")
    } footer: {
      Text("To add a device, sign in to the same account on it.")
        .font(theme.type.footnote).foregroundStyle(theme.muted)
    }
    .settingsRows()

    Section {
      Button("Sign out", role: .destructive) { isConfirmingSignOut = true }
        .accessibilityIdentifier("sync.signOut")
        .confirmationDialog("Sign out of sync?", isPresented: $isConfirmingSignOut, titleVisibility: .visible) {
          Button("Sign out", role: .destructive) { Task { await controller.signOut() } }
        } message: {
          Text("Your tasks stay on this device. They stop syncing with your other devices.")
        }
      Button("Delete account…", role: .destructive) { isConfirmingDelete = true }
        .accessibilityIdentifier("sync.deleteAccount")
        .confirmationDialog("Delete your sync account?", isPresented: $isConfirmingDelete, titleVisibility: .visible) {
          Button("Delete account", role: .destructive) { Task { await deleteAccount() } }
            .accessibilityIdentifier("sync.confirmDelete")
        } message: {
          Text(
            "This deletes \(session.email ?? "your account") and everything synced to it, and signs out every device. "
              + "Each device keeps its own copy of the workspace, and this iPhone keeps its tasks. It can't be undone."
              + (session.usesApple ? " Apple will ask you to confirm it's you." : "")
          )
        }
    } footer: {
      Text("Deleting the account removes everything synced to the server and signs out every device. Each device keeps its own copy.")
        .font(theme.type.footnote).foregroundStyle(theme.muted)
    }
    .settingsRows()
  }

  // MARK: - Signed out

  @ViewBuilder
  private var signedOut: some View {
    if session.phase == .needsSignIn {
      Section {
        Label("Signed out. Sign in again to keep syncing.", systemImage: "exclamationmark.icloud")
          .foregroundStyle(theme.danger)
          .accessibilityIdentifier("sync.needsSignIn")
      }
      .settingsRows()
    }

    if isWelcome {
      Section {
        Text(
          "With an account, your tasks are the same on your phone and computer. "
            + "Tasks already on this device come with you. Syncing through Takt's server costs £1 a year."
        )
        .foregroundStyle(theme.muted)
      }
      .listRowSeparator(.hidden)
      .listRowBackground(Color.clear)
    }

    Section {
      // One row, so no divider runs between the two buttons.
      VStack(spacing: 12) {
        SignInWithAppleButton(.continue) { request in
          appleNonce = SyncAppleNonce.make()
          request.requestedScopes = [.email]
          request.nonce = SyncAppleNonce.sha256(appleNonce)
        } onCompletion: { result in
          signInWithApple(result)
        }
        .signInWithAppleButtonStyle(colorScheme == .dark ? .white : .black)
        .frame(height: 44)
        .clipShape(RoundedRectangle(cornerRadius: theme.radius.control))
        .accessibilityIdentifier("sync.apple")
        // Google's own button (`SyncProviderButton`), in the theme's
        // appearance and at its control radius, beside Apple's native one.
        SyncProviderButton(.google, wording: .continue, isDark: colorScheme == .dark, cornerRadius: theme.radius.control) {
          guard let server = chosenServer() else { return }
          Task { await controller.signIn(with: .google, serverURL: server) }
        }
        .accessibilityIdentifier("sync.google")
      }
      .buttonStyle(.borderless)
      .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: 0, trailing: 0))
      .listRowSeparator(.hidden)
      .listRowBackground(Color.clear)
    } footer: {
      if !isWelcome {
        Text("One account keeps your tasks the same on every device. Syncing through Takt's server costs £1 a year.")
          .font(theme.type.footnote).foregroundStyle(theme.muted)
      }
    }

    Section {
      Picker("Account", selection: $mode) {
        ForEach(SyncAccountForm.Mode.allCases, id: \.self) { Text($0.title).tag($0) }
      }
      .pickerStyle(.segmented)
      .labelsHidden()
      .accessibilityIdentifier("sync.mode")
      TextField("Email", text: $email)
        .textContentType(.username)
        .keyboardType(.emailAddress)
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .submitLabel(.next)
        .accessibilityIdentifier("sync.email")
      HStack {
        Group {
          if showsPassword {
            TextField("Password", text: $password)
          } else {
            SecureField("Password", text: $password)
          }
        }
        .textContentType(mode == .create ? .newPassword : .password)
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .submitLabel(.go)
        .onSubmit { submit() }
        .accessibilityIdentifier("sync.password")
        Button {
          showsPassword.toggle()
        } label: {
          Image(systemName: showsPassword ? "eye.slash" : "eye").frame(minWidth: 44, minHeight: 32)
        }
        .buttonStyle(.borderless)
        .accessibilityLabel(showsPassword ? "Hide password" : "Show password")
      }
      if let formProblem {
        Text(formProblem)
          .font(theme.type.caption)
          .foregroundStyle(theme.danger)
          .accessibilityIdentifier("sync.formProblem")
      }
      Button(mode.title) { submit() }
        .font(theme.type.body.weight(.semibold))
        .frame(maxWidth: .infinity)
        .disabled(!canSubmit)
        .accessibilityIdentifier(mode == .create ? "sync.signUp" : "sync.signIn")
      if mode == .signIn {
        Button("Forgot password?") { requestPasswordReset() }
          .font(theme.type.callout)
          .accessibilityIdentifier("sync.forgotPassword")
      }
      if let notice {
        Text(notice)
          .font(theme.type.caption)
          .foregroundStyle(theme.muted)
          .accessibilityIdentifier("sync.notice")
      }
    } header: {
      header("Or with email")
    } footer: {
      if mode == .create {
        Text("At least \(SyncAccountForm.minimumPasswordLength) characters.")
          .font(theme.type.footnote).foregroundStyle(theme.muted)
      }
    }
    .settingsRows()
    .onChange(of: mode) { clearProblems() }
    .onChange(of: email) { formProblem = nil }
    .onChange(of: password) { formProblem = nil }
    .onAppear(perform: prefill)

    // A self-hoster finds this in Settings; it has no place on the first-run screen.
    if !isWelcome {
    Section {
      DisclosureGroup("Use a different server", isExpanded: $usesOtherServer) {
        TextField(SyncServer.defaultURL.absoluteString, text: $serverURL)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
          .keyboardType(.URL)
          .font(theme.type.callout)
          .accessibilityIdentifier("sync.server")
      }
    } footer: {
      Text("For a server you run yourself. Leave it as it is to use Takt's.")
        .font(theme.type.footnote).foregroundStyle(theme.muted)
    }
    .settingsRows()
    }
  }

  private var canSubmit: Bool {
    !email.trimmingCharacters(in: .whitespaces).isEmpty && !password.isEmpty
  }

  private func submit() {
    guard canSubmit else { return }
    formProblem = SyncAccountForm.problem(mode: mode, email: email, password: password)
    guard formProblem == nil, let server = chosenServer() else { return }
    notice = nil
    Task {
      switch mode {
      case .create:
        notice = await controller.signUp(email: email, password: password, serverURL: server)
        if controller.signInError == nil { password = "" }
      case .signIn:
        if await controller.signIn(email: email, password: password, serverURL: server) { password = "" }
      }
    }
  }

  private func clearProblems() {
    formProblem = nil
    notice = nil
    controller.signInError = nil
  }

  /// The native sheet answered: hand Apple's identity token to Supabase.
  private func signInWithApple(_ result: Result<ASAuthorization, any Error>) {
    switch result {
    case .success(let authorization):
      guard let credential = authorization.credential as? ASAuthorizationAppleIDCredential,
        let data = credential.identityToken, let idToken = String(data: data, encoding: .utf8)
      else {
        controller.signInError = "Apple didn't send a sign-in token. Try again."
        return
      }
      guard let server = chosenServer() else { return }
      let nonce = appleNonce
      Task { await controller.signInWithApple(idToken: idToken, nonce: nonce, serverURL: server) }
    case .failure(let error):
      // Closing the sheet is an answer, not a failure.
      if (error as? ASAuthorizationError)?.code == .canceled { return }
      controller.signInError = error.localizedDescription
    }
  }

  /// Deletes the account. One that signs in with Apple asks Apple first, for
  /// the code the server needs to revoke it; someone who can't give one can
  /// still delete.
  private func deleteAccount() async {
    guard session.usesApple else {
      await controller.deleteAccount()
      return
    }
    do {
      let code = try await AppleReauthorization.code(for: session.appleUserID)
      await controller.deleteAccount(appleAuthorizationCode: code)
    } catch {
      appleProblem =
        error as? SyncError == .cancelled ? "Apple didn't confirm it's you." : error.localizedDescription
      isOfferingDeleteWithoutApple = true
    }
  }

  /// Emails a reset link for the typed address.
  private func requestPasswordReset() {
    notice = nil
    Task { notice = await controller.requestPasswordReset(email: email) }
  }

  /// The hosted server, unless the disclosure names another.
  private func chosenServer() -> URL? {
    guard let url = SyncServer.url(from: serverURL) else {
      controller.signInError = "That server address isn't a web address."
      return nil
    }
    return url
  }

  /// After a refused session, the same email and server again.
  private func prefill() {
    if email.isEmpty, let remembered = session.rememberedEmail {
      email = remembered
      mode = .signIn
    }
    if let server = session.rememberedServerURL, server != SyncServer.defaultURL {
      serverURL = server.absoluteString
      usesOtherServer = true
    }
  }

  private func header(_ text: String) -> some View {
    SettingsGroupLabel(text)
  }

  private var showsTaktSync: Bool {
    session.account?.subscription?.required == true || session.phase == .needsSubscription
      || session.credentials?.serverURL.host == SyncServer.defaultURL.host
  }
}

/// Takt Sync on Takt's hosted server: whether this account has it, and the
/// £1-a-year purchase. A self-hosted server never asks, and never shows it.
private struct TaktSyncSection: View {
  let theme: Theme
  let controller: SyncController
  @State private var purchase = TaktSyncPurchase.shared

  /// Apple's standard licence agreement, which is Takt's terms of use.
  private static let termsURL = URL(string: "https://www.apple.com/legal/internet-services/itunes/dev/stdeula/")!
  private static let privacyURL = URL(string: "https://takt.maybeitssoftware.co.uk/privacy/")!

  private var session: SyncSession { controller.session }
  private var subscription: SyncSubscription? { session.account?.subscription }
  /// Has Takt Sync, bought or given. Not `active`, which a server that isn't
  /// charging yet reports for every account: the purchase would never show.
  private var isEntitled: Bool { subscription?.entitled == true || purchase.isActive }

  var body: some View {
    Section {
      LabeledContent("Takt Sync") {
        Text(statusText).foregroundStyle(isEntitled ? theme.ink : theme.muted)
      }
      if !isEntitled {
        if purchase.isAvailable {
          Button {
            Task { await purchase.subscribe(then: refreshed) }
          } label: {
            Label("Subscribe — \(purchase.product?.localizedPriceString ?? "£1") a year", systemImage: "icloud")
          }
          .disabled(purchase.isWorking || purchase.product == nil)
          .accessibilityIdentifier("sync.subscribe")
        } else {
          Text("Purchases aren't available in this build.").foregroundStyle(theme.muted)
        }
      }
      if purchase.isAvailable {
        Button("Restore purchases") { Task { await purchase.restore(then: refreshed) } }
          .disabled(purchase.isWorking)
      }
      if let problem = purchase.problem {
        Text(problem).font(theme.type.footnote).foregroundStyle(theme.danger)
      }
    } header: {
      Text("Takt Sync").font(theme.type.caption).foregroundStyle(theme.muted).textCase(nil)
    } footer: {
      VStack(alignment: .leading, spacing: 6) {
        Text(
          "Syncing through Takt's server costs £1 a year, and one purchase covers every device on this account. "
            + "The server is open source: host it yourself and sync is free, with every feature."
        )
        // App Review guideline 3.1.2: the renewal terms and both links, beside the purchase.
        Text(
          "Takt Sync renews automatically each year unless you cancel at least 24 hours before it ends. "
            + "Cancel any time in Settings → your name → Subscriptions."
        )
        HStack(spacing: 12) {
          Link("Terms of Use", destination: Self.termsURL)
          Link("Privacy Policy", destination: Self.privacyURL)
        }
        .foregroundStyle(theme.ink)
        .underline()
      }
      .font(theme.type.footnote).foregroundStyle(theme.muted)
    }
    .settingsRows()
    .task(id: session.credentials?.accountId) {
      await purchase.prepare(account: session.credentials?.accountId)
    }
  }

  private var statusText: String {
    if subscription?.comp == true { return "Included" }
    guard isEntitled else { return "Not subscribed" }
    if let until = subscription?.expiresDate {
      return "Until \(until.formatted(date: .abbreviated, time: .omitted))"
    }
    return "Active"
  }

  /// After a purchase: the server hears from RevenueCat within seconds, so
  /// ask it again and sync.
  private func refreshed() async {
    try? await Task.sleep(for: .seconds(2))
    try? await session.refreshAccount()
    await controller.syncNow()
  }
}
