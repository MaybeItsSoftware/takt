@testable import TaktSync
import XCTest

final class SyncAccountFormTests: XCTestCase {
  func testOfferedOnlyToSomeoneNewWhoHasNotSeenIt() {
    XCTAssertTrue(SyncAccountForm.shouldOfferSync(seen: false, signedIn: false, signedInBefore: false))
    XCTAssertFalse(SyncAccountForm.shouldOfferSync(seen: true, signedIn: false, signedInBefore: false))
    XCTAssertFalse(SyncAccountForm.shouldOfferSync(seen: false, signedIn: true, signedInBefore: false))
    XCTAssertFalse(SyncAccountForm.shouldOfferSync(seen: false, signedIn: false, signedInBefore: true))
  }

  func testEmailHasToLookLikeOne() {
    for bad in ["adam", "@example.com", "adam@", "a@b@c", "a dam@example.com"] {
      XCTAssertEqual(
        SyncAccountForm.problem(mode: .signIn, email: bad, password: "password1"),
        "Enter an email address like name@example.com.", bad)
    }
    XCTAssertNil(SyncAccountForm.problem(mode: .signIn, email: " adam@example.com ", password: "x"))
  }

  func testOnlyANewPasswordHasALengthRule() {
    XCTAssertEqual(
      SyncAccountForm.problem(mode: .create, email: "a@b.co", password: "1234567"),
      "Use at least 8 characters for the password.")
    XCTAssertNil(SyncAccountForm.problem(mode: .create, email: "a@b.co", password: "12345678"))
    XCTAssertNil(SyncAccountForm.problem(mode: .signIn, email: "a@b.co", password: "1234567"))
  }
}
