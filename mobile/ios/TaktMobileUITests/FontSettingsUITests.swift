import XCTest

/// Settings → Fonts, end to end: pick a face and a size, then reset. The
/// screenshots are kept on the result bundle.
final class FontSettingsUITests: XCTestCase {
  func testChooseAFontAndSizeThenReset() {
    continueAfterFailure = false
    let app = XCUIApplication()
    app.launchArguments = ["-uiTesting"]
    app.launch()

    app.tabBars.buttons["Lists"].tap()
    let settings = app.buttons["toolbar.settings"]
    XCTAssertTrue(settings.waitForExistence(timeout: 10))
    settings.tap()
    attach(app, "settings")

    let fonts = app.buttons["settings.fonts"]
    XCTAssertTrue(fonts.waitForExistence(timeout: 5))
    fonts.tap()

    // A choice left by an earlier run is cleared first.
    let reset = app.buttons["settings.fonts.reset"]
    XCTAssertTrue(reset.waitForExistence(timeout: 5))
    if reset.isEnabled { reset.tap() }
    attach(app, "fonts-default")

    app.buttons["settings.fonts.body"].tap()
    let inter = app.buttons["settings.fonts.choice.Inter"]
    XCTAssertTrue(inter.waitForExistence(timeout: 5))
    attach(app, "fonts-picker")
    inter.tap()

    XCTAssertTrue(reset.waitForExistence(timeout: 5))
    XCTAssertTrue(reset.isEnabled)
    app.segmentedControls["settings.fonts.size"].buttons["130%"].tap()
    attach(app, "fonts-chosen")

    reset.tap()
    XCTAssertFalse(reset.isEnabled)
  }

  private func attach(_ app: XCUIApplication, _ name: String) {
    let attachment = XCTAttachment(screenshot: app.screenshot())
    attachment.name = name
    attachment.lifetime = .keepAlways
    add(attachment)
  }
}
