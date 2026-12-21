# Signing and antivirus

Researched on 2026-12-20. Nothing was scanned or uploaded.

## Decision

The launch order chosen on 2026-12-20:

1. **Microsoft Store first.** A Microsoft Store edition, which the Store signs,
   so users see no SmartScreen warning.
2. **A public repository at the same time.** The GitHub downloads ship unsigned
   from 1.0.0, and SmartScreen warns on first launch until SignPath signs them.
   Each release gets a local Defender scan, and goes to Microsoft or another
   vendor only when something flags it.
3. **SignPath Foundation once Rekey has users.** Apply then, sign the GitHub
   downloads, and add Rekey to winget.

## Summary

1. Free signing from SignPath Foundation, plus a Microsoft submission for any
   build that gets flagged, is the right pair. Signing builds publisher
   reputation across releases. A submission clears one specific build.
2. Neither one clears other antivirus engines, and nobody can promise zero
   flags. winget scans every submission with several engines and rejects a
   package whose flag the vendor won't withdraw.
3. SignPath requires a public, already-released project with "verifiable
   reputation". The Microsoft Store route needs neither.

## Other antivirus engines

1. An unsigned Rust exe is most likely to be flagged by ML engines: Defender
   `!ml`, SentinelOne Static ML, CrowdStrike, and Elastic. This is an inference;
   no Rekey build was checked against them.
2. Behavior categories are the second risk. ESET's allowlist form asks
   developers to declare "System Modifying Software", "Tracking Software", or
   "Remote Control Software", and asks about signing, version info, and packers.
   <https://support.eset.com/en/kb3345-how-do-i-whitelist-my-software-with-eset>

## Checking a build without uploading it

1. Uploading to VirusTotal shares the file with 70+ vendors and with paying
   VirusTotal customers. <https://docs.virustotal.com/docs/how-it-works>
2. A lookup by SHA-256 uploads nothing, but returns results only if someone
   already uploaded the file.
3. For a local Defender scan, run `MpCmdRun -SignatureUpdate`, then
   `MpCmdRun -Scan -ScanType 3 -File <path>`. To mirror winget's check, install
   the build and run a full scan.
4. To test other engines, install the free editions of ESET, Kaspersky,
   Bitdefender, and Avast in throwaway VMs.

## False-positive routes

Sources: <https://docs.virustotal.com/docs/false-positive-contacts> and
<https://github.com/yaronelh/False-Positive-Center>

1. **Microsoft:** <https://www.microsoft.com/en-us/wdsi/filesubmission>, as
   "Software developer".
2. **Avast, AVG:** <https://www.avast.com/report-false-positive>
3. **Norton, Symantec:** <https://submit.norton.com> and
   <https://symsubmit.symantec.com/>
4. **Bitdefender:** <https://www.bitdefender.com/consumer/support/answer/40673/>
5. **ESET:** <samples@eset.com>; allowlisting at <whitelist@eset.sk>
6. **Kaspersky:** <https://opentip.kaspersky.com/>
7. **Sophos:** <https://support.sophos.com/support/s/filesubmission>
8. **Trend Micro:**
   <https://www.trendmicro.com/en_us/about/legal/detection-reevaluation.html>
9. **McAfee, Trellix:** <virus_research@mcafee.com> and
   <datasubmission@trellix.com>
10. **CrowdStrike:** <VTscanner@crowdstrike.com>
11. **SentinelOne:** <report@sentinelone.com>

## SignPath Foundation

1. A project must "already be released in the form that should be signed", be
   actively maintained, and, for executables, have "a certain verifiable
   reputation". Acceptance is at SignPath's sole discretion, and every release
   needs manual approval. <https://signpath.org/terms>
2. In March 2026, SignPath rejected a new project for lack of reputation and
   offered to look again given evidence of usage.
3. It signs Espanso and other input tools, so a keyboard hook isn't a blocker.
   <https://signpath.org/projects>
4. Expect weeks, with a first rejection possible. Users see "SignPath
   Foundation" as the publisher.

## Microsoft Store

1. The developer account is free for individuals after an ID check.
   <https://learn.microsoft.com/windows/apps/publish/whats-new-individual-developer>
2. The Store signs the MSIX package, so users see no SmartScreen warning.
3. `runFullTrust` needs a written justification. The keyboard hook and
   `SendInput` need no extra capability. Policy 10.2.8 requires the user's
   consent before an app changes how Windows behaves.
4. The Store edition starts with Windows through `windows.startupTask`.

## winget

1. Every submission runs through several antivirus engines. A flag the vendor
   can't confirm as false fails the submission with `Binary-Validation-Error`.
   <https://learn.microsoft.com/windows/package-manager/package/repository>
2. It's unclear whether winget installs skip SmartScreen. In
   <https://github.com/microsoft/winget-cli/issues/6232>, winget marks its
   downloads as coming from the internet.

## Not verified

1. Whether each new build needs its own Microsoft submission.
2. Whether Defender's ML trusts binaries the Store signed.
3. How each engine scores a real Rekey build.
