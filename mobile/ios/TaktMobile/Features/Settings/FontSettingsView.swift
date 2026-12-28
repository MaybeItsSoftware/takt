import TaktCore
import SwiftUI

/// Settings → Fonts: a face for the interface, headings and numerals, and a
/// text size, laid over whichever theme is chosen so that switching theme
/// keeps them. Android's Appearance → Fonts, with the faces the app ships.
struct FontSettingsView: View {
  @Environment(\.theme) private var theme
  @Environment(ThemeStore.self) private var themes

  var body: some View {
    let override = themes.typography
    let themeType = themes.themeSpecification.structure.typography
    List {
      Section {
        ForEach(ThemeFontRole.allCases) { role in
          let family = override.family(for: role)
          let face = role.face(in: themeType)
          NavigationLink {
            FontPickerView(role: role)
          } label: {
            LabeledContent {
              Text(family ?? "Theme default")
                .font(FontPreview.font(family, over: face, size: theme.type.scale.body))
            } label: {
              Text(role.title)
            }
          }
          .accessibilityIdentifier("settings.fonts.\(role.rawValue)")
        }
      }
      .settingsRows()

      Section {
        Picker(
          "Text size",
          selection: Binding(
            get: { ThemeTypographyOverride.nearestTextScale(override.effectiveTextScale) },
            set: { scale in
              var next = override
              next.textScale = scale == 1 ? nil : scale
              themes.setTypography(next)
            })
        ) {
          ForEach(ThemeTypographyOverride.textScales, id: \.self) { scale in
            Text("\(Int((scale * 100).rounded()))%").tag(scale)
          }
        }
        .pickerStyle(.segmented)
        .accessibilityIdentifier("settings.fonts.size")
      } header: {
        SettingsGroupLabel("Text size")
      }
      .settingsRows()

      Section {
        VStack(alignment: .leading, spacing: theme.space.xs) {
          Text("Plan the week").font(theme.type.title)
          Text("Draft the release notes and send them for review before Thursday.").font(theme.type.body)
          Text("25:00").font(theme.type.numeralBody).foregroundStyle(theme.primary)
        }
        .foregroundStyle(theme.ink)
        .padding(.vertical, theme.space.sm)
        .accessibilityElement(children: .combine)
      } header: {
        SettingsGroupLabel("Preview")
      }
      .settingsRows()

      Section {
        Button("Reset to theme") { themes.setTypography(ThemeTypographyOverride()) }
          .disabled(override.isEmpty)
          .accessibilityIdentifier("settings.fonts.reset")
      } footer: {
        Text("Fonts stay on this device and apply over every theme.")
          .font(theme.type.caption)
          .foregroundStyle(theme.muted)
      }
      .settingsRows()
    }
    .font(theme.type.body)
    .macSettingsList()
    .background(theme.paper)
    .navigationTitle("Fonts")
    .navigationBarTitleDisplayMode(.inline)
  }
}

/// The faces one role can be set in: the theme's own, then every bundled
/// family, each name written in itself.
private struct FontPickerView: View {
  @Environment(\.theme) private var theme
  @Environment(ThemeStore.self) private var themes
  @Environment(\.dismiss) private var dismiss
  let role: ThemeFontRole

  var body: some View {
    let face = role.face(in: themes.themeSpecification.structure.typography)
    List {
      Section {
        row("Theme default", family: nil, face: face)
        ForEach(BundledFontFamily.ordered(for: role)) { bundled in
          row(bundled.name, family: bundled.name, face: face)
        }
      }
      .settingsRows()
    }
    .macSettingsList()
    .background(theme.paper)
    .navigationTitle(role.title)
    .navigationBarTitleDisplayMode(.inline)
  }

  private func row(_ title: String, family: String?, face: ThemeFontFace) -> some View {
    let isSelected = themes.typography.family(for: role) == family
    return Button {
      themes.setTypography(themes.typography.setting(family, for: role))
      dismiss()
    } label: {
      HStack(spacing: theme.space.md) {
        Text(title)
          .font(FontPreview.font(family, over: face, size: theme.type.scale.title))
          .foregroundStyle(theme.ink)
        Spacer(minLength: theme.space.sm)
        if isSelected {
          Image(systemName: "checkmark").font(theme.type.glyph(13, .semibold)).foregroundStyle(theme.primary)
        }
      }
      .frame(minHeight: theme.touchTarget)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityAddTraits(isSelected ? .isSelected : [])
    .accessibilityIdentifier("settings.fonts.choice.\(family ?? "default")")
  }
}

/// The font a choice would draw in: the family, with the theme's own request
/// behind it.
private enum FontPreview {
  static func font(_ family: String?, over face: ThemeFontFace, size: CGFloat) -> Font {
    let families = family.map { [$0] + face.families } ?? face.families
    return Theme.ResolvedFace(ThemeFontFace(families: families, design: face.design)).font(size, .regular, .body)
  }
}
