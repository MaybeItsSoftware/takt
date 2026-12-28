import TaktCore
import XCTest

@testable import Takt

@MainActor
final class FontSettingsTests: XCTestCase {
  private var suite: String!
  private var defaults: UserDefaults!

  override func setUp() async throws {
    suite = "FontSettingsTests-\(UUID().uuidString)"
    defaults = UserDefaults(suiteName: suite)
  }

  override func tearDown() async throws {
    defaults.removePersistentDomain(forName: suite)
  }

  func testAChoiceAppliesAtOnceAndSurvivesARelaunch() {
    let themes = ThemeStore(defaults: defaults)
    let base = themes.themeSpecification.structure.typography
    themes.setTypography(ThemeTypographyOverride(bodyFamily: "Inter", textScale: 1.2))

    XCTAssertEqual(themes.theme.structure.typography.body.families.first, "Inter")
    XCTAssertGreaterThan(themes.theme.structure.typography.bodySize, base.bodySize)
    // The theme itself is untouched, for the "theme default" rows.
    XCTAssertEqual(themes.themeSpecification.structure.typography, base)

    let relaunched = ThemeStore(defaults: defaults)
    XCTAssertEqual(relaunched.typography, themes.typography)
    XCTAssertEqual(relaunched.theme.structure.typography.body.families.first, "Inter")
  }

  func testResetHandsEverythingBackToTheTheme() {
    let themes = ThemeStore(defaults: defaults)
    themes.setTypography(ThemeTypographyOverride(monoFamily: "Geist Mono"))
    themes.setTypography(ThemeTypographyOverride())

    XCTAssertTrue(themes.typography.isEmpty)
    XCTAssertEqual(themes.theme.structure.typography, themes.themeSpecification.structure.typography)
    XCTAssertTrue(ThemeStore(defaults: defaults).typography.isEmpty)
  }

  /// Every family the picker offers has to be registered, or choosing it
  /// would silently draw the theme's face.
  func testEveryOfferedFamilyIsInstalled() {
    for family in BundledFontFamily.all {
      XCTAssertEqual(
        Theme.ResolvedFace(ThemeFontFace(families: [family.name], design: family.design)).family, family.name)
    }
  }
}
