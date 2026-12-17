# Code signing for the Windows downloads

Right now the installers and programs are **not signed**. Windows then shows
"Windows protected your PC" (SmartScreen) the first time someone runs them; they
press **More info**, then **Run anyway**. Signing puts a verified publisher name on
the files, so Windows and antivirus programs trust them sooner. (SmartScreen still
learns a new signer's reputation over the first downloads; no certificate skips
that completely.)

The release workflow (`.github/workflows/release.yml`) is ready for two services.
Signing stays off until the owner sets the repository variable `SIGNING` and adds
that service's secrets. With `SIGNING` unset, the signing jobs are skipped and
everything else works as before. Nobody has signed up or applied for anything.

| | SignPath Foundation | Azure Artifact Signing (Microsoft) |
|---|---|---|
| Cost | Free for open-source projects | Basic plan $9.99 a month (5,000 signatures), $0.005 per extra signature; needs a paid Azure subscription |
| Who can get it | Open-source projects that SignPath accepts (rules below) | Individual developers in the United States or Canada; organizations in more countries |
| Name on the files | "SignPath Foundation" (the certificate is theirs) | Your own verified name |
| Each release | A team member approves each signing request in SignPath | Automatic |
| Official pages | https://signpath.org/ and https://signpath.org/terms | https://azure.microsoft.com/en-us/products/artifact-signing and https://learn.microsoft.com/azure/artifact-signing/quickstart |

Prices and rules as read on 2026-12-17 from the official pages above. Check them
again before you sign up; they can change.

## Option A: SignPath Foundation (free)

### What the project has to meet first

From SignPath Foundation's conditions (https://signpath.org/terms):

1. **An OSI-approved open-source license for all of it.** The repo has no
   `LICENSE` file yet. Pick one (MIT or Apache-2.0 are common) and add it. The
   full build with Kokoro is GPL-3.0 as a whole because of eSpeak NG
   (see CREDITS.md); GPL-3.0 is OSI-approved, so that is fine. No commercial
   dual-licensing, and no closed-source parts in what gets signed.
2. **Already released.** The project must already be released in the form that
   gets signed: publish a first, unsigned release (see tools/release/README.md).
3. **A code signing policy on the project's home page** (the README is fine). It
   must name the team and their roles (authors, reviewers, approvers), carry
   SignPath's free-signing attribution line, and say what the program does with
   privacy (for example: it fetches public feeds, asks api.github.com once a day
   for a newer release, and sends no personal data). SignPath gives the exact
   wording when they accept the project.
4. **Multi-factor sign-in** for everyone on the team, on GitHub and on SignPath.
5. **Own code only.** Only programs built from this repo's source get signed
   (`northern-lights.exe`, `northern-lights-whisper.exe`, the installers). Other people's
   DLLs (ONNX Runtime, DirectML) may ride along unsigned.
6. **Metadata in the files.** Signed programs must carry a product name and
   version. Done: `crates/server/build.rs` and `crates/whisper-helper/build.rs`
   write them on Windows (product name "Northern Lights"), and the installer sets
   the same product name.
7. **Built in CI from the source.** Done: the release workflow builds on GitHub's
   runners.
8. **Uninstall.** Done: the installer adds an uninstall entry.
9. **Reputation.** SignPath checks the project's reputation first and may say no.
   They also don't sign "hacking tools". The Cyber panel only lists public
   vulnerability notices (CISA KEV, NVD, EPSS); it scans nothing. Say so when you
   apply.

### Steps for the owner

1. Do items 1 to 4 above.
2. Apply on https://signpath.org/ (the "Apply" link). Wait for their answer.
3. Once accepted, in SignPath (https://app.signpath.io/):
   - Add the predefined **GitHub.com** trusted build system to your organization and
     link it to the project (https://docs.signpath.io/trusted-build-systems/github).
   - Install the SignPath GitHub App on the repo: https://github.com/apps/signpath
   - Make an **artifact configuration** for the project with this content (it signs
     every `.exe` at the top of the uploaded zip and checks their product name):

     ```xml
     <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
       <zip-file>
         <pe-file-set product-name="Northern Lights">
           <include path="*.exe" min-matches="1" max-matches="unbounded" />
           <for-each>
             <authenticode-sign />
           </for-each>
         </pe-file-set>
       </zip-file>
     </artifact-configuration>
     ```

     (Syntax: https://docs.signpath.io/artifact-configuration/syntax. The workflow
     sends this twice per build: first the program folder, then the installer.)
   - Note the **signing policy** slug (usually `release-signing`), and make a CI
     user with an **API token** that may submit to that policy.
4. In GitHub: the repo's **Settings > Secrets and variables > Actions**:
   - Secret `SIGNPATH_API_TOKEN`: the API token.
   - Variables: `SIGNING` = `signpath`, `SIGNPATH_ORGANIZATION_ID`,
     `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG`,
     `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG`.
5. Make a release (tools/release/README.md). Each run asks for four approvals in
   SignPath (program and installer, for each of the two builds); a team member
   approves them there. The workflow waits for them.

Cost: free.

## Option B: Azure Artifact Signing (paid, your own name)

Formerly called Trusted Signing. Individual developers must be in the United
States or Canada, with a paid Azure subscription whose billing account type is
Individual and whose name and address match a government ID
(https://learn.microsoft.com/azure/artifact-signing/quickstart).

1. Make an Azure account with a paid subscription: https://azure.microsoft.com/
2. Follow the quickstart (https://learn.microsoft.com/azure/artifact-signing/quickstart):
   register the `Microsoft.CodeSigning` resource provider, create an Artifact
   Signing account (Basic plan), complete identity validation, then create a
   **Public Trust** certificate profile.
3. Make an app registration (service principal) with a client secret, and give it
   the **Artifact Signing Certificate Profile Signer** role on the account
   (https://learn.microsoft.com/azure/artifact-signing/how-to-signing-integrations).
4. In GitHub: **Settings > Secrets and variables > Actions**:
   - Secrets: `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`.
   - Variables: `SIGNING` = `azure`, `AZURE_SIGNING_ENDPOINT` (the region's
     endpoint, like `https://eus.codesigning.azure.net/`), `AZURE_SIGNING_ACCOUNT`
     (the account name), `AZURE_CERTIFICATE_PROFILE` (the profile name).
5. Make a release. The workflow signs with Microsoft's action
   (https://github.com/Azure/artifact-signing-action) and checks the signatures.

Cost: $9.99 a month on the Basic plan (5,000 signatures a month; a release uses
four), billed for the whole month whatever day you start, plus Azure's own
charges for anything else you create. Source:
https://azure.microsoft.com/en-us/products/artifact-signing (FAQ) and
https://learn.microsoft.com/azure/artifact-signing/faq.

## What gets signed

- `northern-lights.exe` and, in the full build, `northern-lights-whisper.exe`, before the
  installer and the zip are made, so both carry the signed programs.
- The two installers (`*-setup.exe`).
- Not signed: Inno Setup's uninstaller inside the install folder (`unins000.exe`;
  only the service's own Inno Setup integration could sign it), and the ONNX
  Runtime and DirectML DLLs, which are Microsoft's files.

`SHA256SUMS.txt` is made after signing, so its checksums match the signed files
the app downloads and checks.
