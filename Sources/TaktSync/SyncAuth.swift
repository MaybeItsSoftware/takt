import AuthenticationServices
import CryptoKit
import Foundation
import Auth

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Who Supabase says is signed in.
public struct SyncAuthUser: Equatable, Sendable {
  public var id: String
  public var email: String?
  /// The name and picture the provider gave Supabase — Google's or Apple's
  /// profile — for the account button. Nil for an email-and-password account.
  public var name: String?
  public var avatarURL: URL?
  /// Whether Sign in with Apple is one of the account's ways in, so deleting
  /// it has an Apple grant to revoke.
  public var usesApple: Bool
  /// Apple's own id for the person, when Supabase has said it.
  public var appleUserID: String?

  public init(
    id: String, email: String?, name: String? = nil, avatarURL: URL? = nil, usesApple: Bool = false,
    appleUserID: String? = nil
  ) {
    self.id = id
    self.email = email
    self.name = name
    self.avatarURL = avatarURL
    self.usesApple = usesApple
    self.appleUserID = appleUserID
  }
}

/// The providers signed in to through Supabase's web flow.
public enum SyncOAuthProvider: String, Sendable {
  case google
  case apple
}

/// Accounts, as `SyncSession` needs them: signing in and out with Supabase,
/// and the access token the transport sends. `SupabaseSyncAuth` is the real
/// one; tests use a fake, so they never reach the network.
public protocol SyncAuthenticating: SyncAccessTokenProvider {
  /// The user of the stored session, if there is one. It may have expired.
  var currentUser: SyncAuthUser? { get }
  func signIn(email: String, password: String) async throws -> SyncAuthUser
  /// Makes an account. Nil when Supabase wants the address confirmed first,
  /// which it says by sending an email rather than a session.
  func signUp(email: String, password: String) async throws -> SyncAuthUser?
  /// Emails a link that opens the app signed in, to choose a new password.
  func resetPassword(email: String) async throws
  /// Google or Apple in a browser sheet. `SyncError.cancelled` when closed.
  func signIn(with provider: SyncOAuthProvider) async throws -> SyncAuthUser
  /// Sign in with Apple done natively: the identity token, and the nonce
  /// whose hash went into the request.
  func signInWithApple(idToken: String, nonce: String) async throws -> SyncAuthUser
  /// A link from one of Supabase's emails, opened in the app.
  func signIn(fromCallback url: URL) async throws -> SyncAuthUser
  func updatePassword(_ password: String) async throws
  /// Forgets the session here. Other devices stay signed in.
  func signOut() async
}

/// Supabase Auth, keeping its session in the Keychain.
public final class SupabaseSyncAuth: SyncAuthenticating {
  let client: AuthClient

  /// `keychainService` keeps the product's old name, Priority, for the same
  /// reason `KeychainSyncCredentialStore`'s does.
  ///
  /// `storageKey` names the session's item within the service; nil is the
  /// SDK's default, which Takt's own project has always used.
  public init(
    projectURL: URL = SyncServer.supabaseURL, publishableKey: String = SyncServer.supabasePublishableKey,
    keychainService: String = "uk.co.maybeitsadam.priority.supabase", storageKey: String? = nil
  ) {
    client = AuthClient(
      url: projectURL.appending(path: "auth/v1"),
      headers: ["apikey": publishableKey],
      flowType: .pkce,
      redirectToURL: SyncServer.authCallbackURL,
      storageKey: storageKey,
      // The SDK's own Keychain storage, readable after first unlock so a
      // background refresh can sync.
      localStorage: KeychainLocalStorage(service: keychainService),
      // The transport asks for a token before every request, and that
      // refreshes one about to expire; no timer is needed besides.
      autoRefreshToken: false,
      emitLocalSessionAsInitialSession: true)
  }

  /// Accounts on `endpoints`' auth server. Each host keeps its session under a
  /// key of its own, so a session from a retired or different auth server can
  /// never be mistaken for the current one.
  public convenience init(endpoints: SyncEndpoints) {
    self.init(
      projectURL: endpoints.supabaseURL, publishableKey: endpoints.supabaseKey,
      storageKey: "sb-\(endpoints.supabaseURL.host() ?? "self-hosted")-auth-token")
  }

  public var currentUser: SyncAuthUser? { client.currentSession.map { Self.user($0.user) } }

  public func accessToken() async throws -> String {
    do {
      return try await client.session.accessToken
    } catch {
      throw Self.refreshError(error)
    }
  }

  public func refreshedAccessToken() async throws -> String {
    do {
      return try await client.refreshSession().accessToken
    } catch {
      throw Self.refreshError(error)
    }
  }

  public func signIn(email: String, password: String) async throws -> SyncAuthUser {
    Self.user(try await client.signIn(email: email, password: password).user)
  }

  public func signUp(email: String, password: String) async throws -> SyncAuthUser? {
    switch try await client.signUp(email: email, password: password, redirectTo: SyncServer.authCallbackURL) {
    case .session(let session): Self.user(session.user)
    case .user: nil
    }
  }

  public func resetPassword(email: String) async throws {
    try await client.resetPasswordForEmail(email, redirectTo: SyncServer.authCallbackURL)
  }

  public func signIn(with provider: SyncOAuthProvider) async throws -> SyncAuthUser {
    let session = try await client.signInWithOAuth(
      provider: provider == .google ? .google : .apple, redirectTo: SyncServer.authCallbackURL
    ) { @MainActor url in
      try await WebSignIn.run(url, callbackScheme: SyncServer.authCallbackURL.scheme ?? "takt")
    }
    return Self.user(session.user)
  }

  public func signInWithApple(idToken: String, nonce: String) async throws -> SyncAuthUser {
    let session = try await client.signInWithIdToken(
      credentials: OpenIDConnectCredentials(provider: .apple, idToken: idToken, nonce: nonce))
    return Self.user(session.user)
  }

  public func signIn(fromCallback url: URL) async throws -> SyncAuthUser {
    Self.user(try await client.session(from: url).user)
  }

  public func updatePassword(_ password: String) async throws {
    try await client.update(user: UserAttributes(password: password))
  }

  public func signOut() async {
    // Local: signing this device out shouldn't sign out every other one.
    try? await client.signOut(scope: .local)
  }

  static func user(_ user: User) -> SyncAuthUser {
    // Google writes `avatar_url` and `picture`, GitHub-style providers only
    // the first; the name is `full_name` or `name` depending on the provider.
    let metadata = user.userMetadata
    let avatar = (metadata["avatar_url"]?.stringValue ?? metadata["picture"]?.stringValue).flatMap(URL.init(string:))
    let name = metadata["full_name"]?.stringValue ?? metadata["name"]?.stringValue
    let apple = user.identities?.first { $0.provider == "apple" }
    let providers = user.appMetadata["providers"]?.arrayValue?.compactMap(\.stringValue) ?? []
    return SyncAuthUser(
      id: user.id.uuidString.lowercased(), email: user.email, name: name, avatarURL: avatar,
      usesApple: apple != nil || providers.contains("apple"),
      appleUserID: apple?.identityData?["sub"]?.stringValue)
  }

  /// A refresh Supabase refused, or no session to refresh, is signed out.
  /// Anything else, being offline above all, is only a failed attempt.
  static func refreshError(_ error: any Error) -> any Error {
    switch error as? AuthError {
    case .sessionMissing?:
      return SyncError.unauthorized
    case .api(_, _, _, let response)? where [400, 401, 403].contains(response.statusCode):
      return SyncError.unauthorized
    default:
      return error
    }
  }
}

/// A web sign-in in the system's browser sheet, hung from the key window.
/// The callback scheme needs no registering: the sheet catches the redirect
/// itself.
@MainActor
private final class WebSignIn: NSObject, ASWebAuthenticationPresentationContextProviding {
  /// The sheet showing now, held so it lives until it answers.
  private static var current: ASWebAuthenticationSession?
  private static let anchor = WebSignIn()

  static func run(_ url: URL, callbackScheme: String) async throws -> URL {
    defer { current = nil }
    return try await withCheckedThrowingContinuation { continuation in
      let session = ASWebAuthenticationSession(url: url, callbackURLScheme: callbackScheme) { @Sendable url, error in
        // Nonisolated: AuthenticationServices answers from its XPC queue,
        // and a main-actor closure traps the moment it is called there.
        if let url {
          continuation.resume(returning: url)
        } else if let error = error as? ASWebAuthenticationSessionError, error.code == .canceledLogin {
          continuation.resume(throwing: SyncError.cancelled)
        } else {
          continuation.resume(throwing: error ?? SyncError.cancelled)
        }
      }
      session.presentationContextProvider = anchor
      current = session
      if !session.start() {
        current = nil
        continuation.resume(throwing: SyncError.invalid("Couldn't open the sign-in window."))
      }
    }
  }

  nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
    MainActor.assumeIsolated { Self.keyWindow() }
  }

  private static func keyWindow() -> ASPresentationAnchor {
    #if canImport(UIKit)
    let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
    return windows.first(where: \.isKeyWindow) ?? windows.first ?? ASPresentationAnchor()
    #else
    return NSApplication.shared.keyWindow ?? NSApplication.shared.windows.first ?? ASPresentationAnchor()
    #endif
  }
}

/// The nonce for Sign in with Apple: the request carries its SHA-256, and
/// Supabase checks the identity token against the original.
public enum SyncAppleNonce {
  public static func make(length: Int = 32) -> String {
    let characters = Array("0123456789ABCDEFGHIJKLMNOPQRSTUVXYZabcdefghijklmnopqrstuvwxyz-._")
    var generator = SystemRandomNumberGenerator()
    return String((0..<length).map { _ in characters.randomElement(using: &generator)! })
  }

  public static func sha256(_ nonce: String) -> String {
    SHA256.hash(data: Data(nonce.utf8)).map { String(format: "%02x", $0) }.joined()
  }
}
