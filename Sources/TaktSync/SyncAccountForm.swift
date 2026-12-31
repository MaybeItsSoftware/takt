import Foundation

/// The rules of the form that makes or signs in to an account, so they can be
/// tested apart from the screen.
public enum SyncAccountForm {
  public enum Mode: String, CaseIterable, Sendable {
    case create, signIn

    public var title: String { self == .create ? "Create account" : "Sign in" }
  }

  /// The shortest password a new account takes, as the auth server has it.
  public static let minimumPasswordLength = 8

  /// What's wrong with the form, in words for the person, or nil when it can
  /// be sent. Only a new password has a length rule: an old one is the
  /// server's to judge.
  public static func problem(mode: Mode, email: String, password: String) -> String? {
    let email = email.trimmingCharacters(in: .whitespacesAndNewlines)
    if email.isEmpty { return "Enter your email." }
    let parts = email.split(separator: "@", omittingEmptySubsequences: false)
    if parts.count != 2 || parts[0].isEmpty || parts[1].isEmpty || email.contains(where: \.isWhitespace) {
      return "Enter an email address like name@example.com."
    }
    if password.isEmpty { return "Enter your password." }
    if mode == .create && password.count < minimumPasswordLength {
      return "Use at least \(minimumPasswordLength) characters for the password."
    }
    return nil
  }

  /// Whether to show the first-run invitation to make an account: once, to
  /// someone who has never signed in here.
  public static func shouldOfferSync(seen: Bool, signedIn: Bool, signedInBefore: Bool) -> Bool {
    !seen && !signedIn && !signedInBefore
  }
}
