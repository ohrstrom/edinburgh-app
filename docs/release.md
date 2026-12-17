# Releases

## Version

A date without leading zeros: `2026.12.17`, or `2026.12.17-rc.1` for a release candidate. It is only in
[Cargo.toml](../Cargo.toml), `cargo check` takes it over into `Cargo.lock`. In the app for macOS it is without `-rc.1`, as only
numbers are allowed there.

## Make a release

1. Set the version, commit and push.
2. Optional: build the packages without a release, with `gh workflow run release.yml`.
3. Tag the commit. The tag has to match the version, otherwise the workflow stops:
   ```shell
   git tag v2026.12.17-rc.1
   git push origin v2026.12.17-rc.1
   ```
4. [release.yml](../.github/workflows/release.yml) attaches the packages to a draft release, with `-rc` as a pre-release. Check and publish it.

Apps in use offer the release as soon as it is published. They need the tag `vVERSION`, the name
`EDInburgh-VERSION-macos.dmg`, the bundle identifier, the name of the program in it and the Team ID
as they are: with other ones the installed versions cannot update themselves any more.
[update/macos.rs](../core/src/update/macos.rs) checks them. To test that with a notarized image:

```shell
EDI_DMG=$PWD/target/dist/EDInburgh-VERSION-macos.dmg EDI_DMG_VERSION=VERSION \
  cargo test -p edinburgh-app-core --lib notarized -- --ignored
```

| Package | Runs on |
| --- | --- |
| `EDInburgh-VERSION-macos.dmg` | macOS 11 or later, Apple silicon and Intel. Signed and notarized |
| `EDInburgh-VERSION-linux-x86_64.tar.gz` | as recent as Ubuntu 24.04 |
| `EDInburgh-VERSION-windows-x86_64.zip` | Windows, not signed: SmartScreen warns |

## Build for macOS locally

```shell
make package-macos    # target/dist, only for this computer
```

Signed and notarized, with the certificate in the keychain. The first command is needed once and asks for the
issuer ID:

```shell
xcrun notarytool store-credentials edinburgh --key AuthKey_XXX.p8 --key-id XXX
SIGN_IDENTITY="Developer ID Application" NOTARY_PROFILE=edinburgh make package-macos
```

At the end it has to say `accepted` and `source=Notarized Developer ID`. If the status is `Invalid`, this has the reasons:
`xcrun notarytool log SUBMISSION-ID --keychain-profile edinburgh`.

## Certificate and secrets

Needed again when the certificate expires or is replaced. Never put these files into the repository, and keep a
copy in a password manager: the `.p8` can be downloaded only once.

- Certificate: "Developer ID Application" of digris ag. Not "Apple Development" (own devices) or "Apple
  Distribution" (App Store). In Keychain Access, "My Certificates", export it as `.p12` with a password. To check it:
  `/usr/bin/openssl pkcs12 -in Certificates.p12 -nokeys | grep subject`
- Key for the notarization: App Store Connect, Users and Access, Integrations, Team Keys, with the role
  Developer. The key ID is in the list, the issuer ID above it.

| Secret | Content |
| --- | --- |
| `MACOS_CERTIFICATE` | the `.p12` in base64 |
| `MACOS_CERTIFICATE_PASSWORD` | its password |
| `NOTARY_KEY` | content of the `.p8` |
| `NOTARY_KEY_ID`, `NOTARY_ISSUER` | IDs of the key and of its issuer |

```shell
base64 -i Certificates.p12 | gh secret set MACOS_CERTIFICATE
gh secret set MACOS_CERTIFICATE_PASSWORD
gh secret set NOTARY_KEY < AuthKey_XXX.p8
gh secret set NOTARY_KEY_ID
gh secret set NOTARY_ISSUER
```
