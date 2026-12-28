import AuthenticationServices
import TaktSync
import UIKit

/// Apple's sheet once more, for a fresh authorization code.
///
/// Signing in natively leaves nobody holding a token that can be revoked, so
/// deleting the account asks for a code there and then. It works once and
/// lasts five minutes; the server swaps it for a token and revokes that.
@MainActor
final class AppleReauthorization: NSObject {
  /// The request showing now, held so it lives until it answers.
  private static var current: AppleReauthorization?

  private let userID: String?
  private var continuation: CheckedContinuation<String, any Error>?

  private init(userID: String?) {
    self.userID = userID
  }

  /// A code for `userID`, Apple's id for the person signed in, or for whoever
  /// answers when it isn't known. `SyncError.cancelled` when the sheet is closed.
  static func code(for userID: String?) async throws -> String {
    guard current == nil else { throw SyncError.cancelled }
    let request = AppleReauthorization(userID: userID)
    current = request
    defer { current = nil }
    return try await request.run()
  }

  private func run() async throws -> String {
    let request = ASAuthorizationAppleIDProvider().createRequest()
    request.user = userID
    let controller = ASAuthorizationController(authorizationRequests: [request])
    controller.delegate = self
    controller.presentationContextProvider = self
    return try await withCheckedThrowingContinuation { continuation in
      self.continuation = continuation
      controller.performRequests()
    }
  }

  private func finish(_ result: Result<String, any Error>) {
    continuation?.resume(with: result)
    continuation = nil
  }
}

extension AppleReauthorization: ASAuthorizationControllerDelegate {
  func authorizationController(
    controller: ASAuthorizationController, didCompleteWithAuthorization authorization: ASAuthorization
  ) {
    guard let credential = authorization.credential as? ASAuthorizationAppleIDCredential,
      let data = credential.authorizationCode, let code = String(data: data, encoding: .utf8)
    else {
      finish(.failure(SyncError.invalid("Apple didn't send a code.")))
      return
    }
    if let userID, credential.user != userID {
      finish(.failure(SyncError.invalid("That's a different Apple Account from the one you sign in to Takt with.")))
      return
    }
    finish(.success(code))
  }

  func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: any Error) {
    let closed = (error as? ASAuthorizationError)?.code == .canceled
    finish(.failure(closed ? SyncError.cancelled : error))
  }
}

extension AppleReauthorization: ASAuthorizationControllerPresentationContextProviding {
  func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
    let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
    return windows.first(where: \.isKeyWindow) ?? windows.first ?? ASPresentationAnchor()
  }
}
