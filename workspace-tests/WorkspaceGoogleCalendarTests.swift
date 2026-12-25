import Foundation
import TaktWorkspace
import XCTest

/// The switch both phones and the Mac share: whether timed tasks go on the
/// two-way calendar as events (docs/google-calendar.md).
final class WorkspaceGoogleCalendarTests: XCTestCase {
  private var directoryURL: URL!
  private var store: WorkspaceStore!

  override func setUpWithError() throws {
    directoryURL = FileManager.default.temporaryDirectory
      .appendingPathComponent(UUID().uuidString, isDirectory: true)
    try FileManager.default.createDirectory(at: directoryURL, withIntermediateDirectories: true)
    store = try WorkspaceStore(databaseURL: directoryURL.appendingPathComponent("priority.sqlite"))
  }

  override func tearDownWithError() throws {
    store = nil
    try? FileManager.default.removeItem(at: directoryURL)
  }

  func testTimedTasksStayOffTheCalendarUntilTurnedOn() throws {
    XCTAssertFalse(try store.googleCalendarTaskEvents())

    try store.setGoogleCalendarTaskEvents(true)
    // Saving another choice leaves the switch alone.
    try store.setGoogleCalendarPreferences(
      GoogleCalendarPreferences(
        twoWayCalendarID: "takt@group.calendar.google.com", importEvents: false, agendaCalendarIDs: []))
    XCTAssertTrue(try store.googleCalendarTaskEvents())

    try store.setGoogleCalendarTaskEvents(false)
    XCTAssertFalse(try store.googleCalendarTaskEvents())
  }
}
