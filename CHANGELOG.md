# Changelog

## 1.0.0 (2026-12-21)

### Features

- **app:** add rekey.exe with the hook, key injection, tray, and startup
  ([a3637ab](https://github.com/uvw/rekey/commit/a3637ab65eb318987f6ef59693680b27266e328a))
- **core:** add the key engine and config
  ([f333c0a](https://github.com/uvw/rekey/commit/f333c0a84064c5f0ba5787b7140fbbda4012e780))
- **release:** add the installers and release workflows
  ([85b43a5](https://github.com/uvw/rekey/commit/85b43a54d536f8268c123a772f4bd61096a4db6a))
- **release:** ship scaled logo assets in the msix
  ([#71](https://github.com/uvw/rekey/issues/71))
  ([3137fdd](https://github.com/uvw/rekey/commit/3137fdd7e83a2cc68dfd12cdd43ecec4bd31ece6))
- **settings:** add the settings window with 18 languages
  ([d28c6cb](https://github.com/uvw/rekey/commit/d28c6cb3b04c748707c7d2cdf1dd6a57bc2e0fab))
- **site:** add the website
  ([b9e7d6c](https://github.com/uvw/rekey/commit/b9e7d6cb1c7becef1a9e0e4edc28b17b561f6596))
- **update:** add the updater
  ([b40651c](https://github.com/uvw/rekey/commit/b40651c162e8455fc839de5f7fc7a60ab1977e7c))

### Bug fixes

- **app:** keep the download cleanup away from a download being saved
  ([#73](https://github.com/uvw/rekey/issues/73))
  ([3f03e90](https://github.com/uvw/rekey/commit/3f03e90809d6a79ca8f13d7fa03d013b14707fcd))
- finish MSI self-updates in seconds and empty the download folder
  ([#53](https://github.com/uvw/rekey/issues/53))
  ([bd62179](https://github.com/uvw/rekey/commit/bd62179da59139e9ac7e1a61e8978ed39bdb1a14))
- **release:** accept unencrypted keys from every minisign
  ([#15](https://github.com/uvw/rekey/issues/15))
  ([417173a](https://github.com/uvw/rekey/commit/417173ae9d179b24b27630187a1981f5105b469a))
- **settings:** copy WebView2Loader.dll into the profile folder again
  ([#47](https://github.com/uvw/rekey/issues/47))
  ([fe2cd3a](https://github.com/uvw/rekey/commit/fe2cd3afda7a4694547b63a93ced2cfea1942edb))
- **settings:** copy WebView2Loader.dll into the target folder under
  build.build-dir ([#59](https://github.com/uvw/rekey/issues/59))
  ([b63b92d](https://github.com/uvw/rekey/commit/b63b92da88c2388bb36be2556c66e6b7a9e37244))
- **settings:** refuse a null object from the startup task calls
  ([#35](https://github.com/uvw/rekey/issues/35))
  ([d18baab](https://github.com/uvw/rekey/commit/d18baab3d445a77d91ebd3e937afbf7bef2bb3cf))
