fastlane documentation
----

# Installation

Make sure you have the latest version of the Xcode command line tools installed:

```sh
xcode-select --install
```

For _fastlane_ installation instructions, see [Installing _fastlane_](https://docs.fastlane.tools/#installing-fastlane)

# Available Actions

## iOS

### ios tramline

```sh
[bundle exec] fastlane ios tramline
```

Tramline: build a signed IPA with Tramline's version and upload it to TestFlight

### ios listing

```sh
[bundle exec] fastlane ios listing
```

Upload the App Store listing's text and screenshots (scripts/upload_app_store_listing.sh assembles them)

----

This README.md is auto-generated and will be re-generated every time [_fastlane_](https://fastlane.tools) is run.

More information about _fastlane_ can be found on [fastlane.tools](https://fastlane.tools).

The documentation of _fastlane_ can be found on [docs.fastlane.tools](https://docs.fastlane.tools).
