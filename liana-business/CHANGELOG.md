
# Liana Business release notes

## 3.0

This release brings air-gapped signing devices over QR codes to Liana Business, a "Signing devices"
settings section, the BIP-139 wallet backup format, and "Buy" and "Sell" buttons on the home page.
The Windows application now ships as an installer.

Liana Business is built on liana-gui, liana-ui and liana-connect, so it also carries everything
listed under 17.0 in the [Liana release notes](../CHANGELOG.md). Only what is specific to Liana
Business is listed below.

### Breaking changes

- The wallet backup is now exported in the BIP-139 format. Liana Business v2 and below cannot
  import it.
- The Ledger Bitcoin application must be at version 2.6.0 or later. Version 2.2.10, the last one
  available on the end-of-life Ledger Nano S, is accepted with a warning.
- The Windows application is distributed as a `-setup.exe` installer instead of a bare `.exe`.

### Features

- QR signing devices: sign a PSBT, verify an address and register the wallet with an air-gapped
  signing device over QR codes.
- Import a key from a QR signing device in the business installer.
- Add a "Signing devices" section to the business settings, listing the devices of the wallet and
  adding or removing the QR ones. The device a key is fetched from in the installer, QR or USB, is
  recorded in the user's settings.
- Export the wallet backup in the BIP-139 format.
- Add "Buy" and "Sell" buttons to the home page, with a "Buy and sell buttons" toggle in the
  settings to hide them. The toggle is stored in the user's settings.

#### Packaging

- Distribute the Windows application as a `-setup.exe` installer instead of a bare `.exe`, built
  reproducibly with NSIS, and codesign it with a detached Authenticode signature that anyone can
  re-attach to the reproducible installer.

## 2.0

This release reworks the business settings, translates the business installer and settings, and
adds the encrypted descriptor export.

Liana Business is built on liana-gui, liana-ui and liana-connect, so it also carries everything
listed under 16.0 in the [Liana release notes](../CHANGELOG.md). Only what is specific to Liana
Business is listed below.

### Features

- Rework the business settings views.
- Export the encrypted descriptor from the business settings.
- Translate the business installer and settings screens.

### Fixes

- Fix typos and casing in the business installer and settings text.

## 1.0

First release of Liana Business and its installer.

### Features

- Installer: organizations and wallets management.
- Spending-policy template builder.
- Key and signer management with cosigner token support.
- Business settings integration.
- Last-edit tracking on templates.
- Wizardsardine fiat price source.
- Add the liana-business version to the User-Agent header.

### Fixes

- Fix missing "Approve template" action.
- Fix button size in the business installer.
- Reword "Signer" to "Signer email" in the add key modal.
- Leave the new business path timelock empty.
- Fix business key type tooltip.
