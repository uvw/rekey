# WebView2Loader.dll

`WebView2Loader.dll` finds the installed WebView2 runtime and starts it. The
settings window can't open without it, so the build copies it beside every
executable (`crates/rekey-settings/build.rs`).

| Field   | Value                                                                                                                |
| ------- | -------------------------------------------------------------------------------------------------------------------- |
| Package | `Microsoft.Web.WebView2` 1.0.4402.50                                                                                 |
| Source  | <https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.4402.50/microsoft.web.webview2.1.0.4402.50.nupkg> |
| File    | `build/native/x64/WebView2Loader.dll`, signed by Microsoft Corporation                                               |
| SHA-256 | `aab9cedc175f7c4173a864e4d8b5708ccde7a2bd5fd07ea7365e85944e6aaff3`                                                   |
| License | BSD-3-Clause, in `LICENSE.txt`. `NOTICE.txt` is the package's third-party notice.                                    |

To update it, download a newer stable package from nuget.org (a `.nupkg` is a
ZIP), replace the DLL and the two text files, and update the table.
