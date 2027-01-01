//! How the map can look: the styles OpenFreeMap publishes
//! (https://openfreemap.org/quick_start/).

pub const DEFAULT: &str = "liberty";

/// Each style's id, which is its name in the address too, and what Settings
/// calls it.
pub const ALL: [(&str, &str); 5] = [
    (DEFAULT, "Liberty"),
    ("bright", "Bright"),
    ("positron", "Positron"),
    ("dark", "Dark"),
    ("fiord", "Fiord"),
];

/// Whether a preference is the address of a style on another server, put in
/// `desktop.json` by hand (docs/places.md).
fn is_address(style: &str) -> bool {
    style.starts_with("https://")
}

/// The style a preference names. One no longer offered is the default.
pub fn chosen(style: &str) -> &str {
    if is_address(style) || ALL.iter().any(|(id, _)| *id == style) {
        style
    } else {
        DEFAULT
    }
}

pub fn name(style: &str) -> &'static str {
    let style = chosen(style);
    ALL.iter()
        .find(|(id, _)| *id == style)
        .map_or("Custom", |(_, name)| name)
}

/// Where MapLibre reads the style from.
pub fn address(style: &str) -> String {
    let style = chosen(style);
    if is_address(style) {
        style.to_string()
    } else {
        format!("https://tiles.openfreemap.org/styles/{style}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preference_names_a_style_or_gives_its_address() {
        assert_eq!(
            address(DEFAULT),
            "https://tiles.openfreemap.org/styles/liberty"
        );
        assert_eq!(
            address("fiord"),
            "https://tiles.openfreemap.org/styles/fiord"
        );
        assert_eq!(name("dark"), "Dark");
        // One since withdrawn, or not https.
        assert_eq!(address("gone"), address(DEFAULT));
        assert_eq!(name("http://example.com/style.json"), "Liberty");
        let own = "https://maps.example.com/style.json";
        assert_eq!((address(own).as_str(), name(own)), (own, "Custom"));
    }
}
