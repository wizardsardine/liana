# Signing devices

Documentation related to signing devices. It is required signers support Miniscript descriptors.

The connection to the signing devices is implemented in [another
repository](https://github.com/wizardsardine/async-hwi).

The [Liana documentation](https://docs.lianawallet.com/devices/) has a step-by-step guide for each
supported device, from its setup to signing a transaction. If Liana does not detect your device, see
[Fix device detection](https://docs.lianawallet.com/guides/troubleshooting/device-not-detected/).


## [Specter DIY](https://github.com/cryptoadvance/specter-diy)

Version 1.5.0 and above of the firmware is supported for use in P2WSH descriptors.

For use in Taproot descriptors you should use version 1.9.0 or higher.

See the [Specter DIY page](https://docs.lianawallet.com/devices/specter-diy/) of the Liana
documentation, and its [build guide](https://docs.lianawallet.com/devices/specter-diy/build/).

## [Ledger](https://github.com/LedgerHQ/app-bitcoin-new)

The Bitcoin application is supported for use in P2WSH descriptors starting with version 2.1.0. It is
supported for use in Taproot descriptors starting with version 2.2.1.

See the [Ledger page](https://docs.lianawallet.com/devices/ledger/) of the Liana documentation for
a guide to each model.

## [BitBox02](https://github.com/digitalbitbox/bitbox02-firmware)

Version 9.15.0 of the firmware is supported for use in P2WSH descriptors.
Version 9.21.0 of the firmware is supported for use in Taproot descriptors.

See the [BitBox page](https://docs.lianawallet.com/devices/bitbox/) of the Liana documentation for
a guide to each model.

## [Coldcard](https://github.com/Coldcard/firmware)

Support for use in both P2WSH and Taproot descriptors has only been released in Beta as of this
writing. It is only supported by the [Edge
firmware](https://github.com/Coldcard/firmware?tab=readme-ov-file#long-lived-branches).
For use in Taproot descriptors you should use version 6.3.3 or higher.

See the [Coldcard page](https://docs.lianawallet.com/devices/coldcard/) of the Liana documentation
for a guide to each model. To sign with an SD card instead of USB, see [Sign
air-gapped](https://docs.lianawallet.com/guides/air-gapped-signing/).


## [Jade and Jade Plus](https://github.com/Blockstream/Jade)

Version 1.0.30 of the firmware is supported for use in P2WSH descriptors.

Support for use in Taproot descriptors is not yet available in the firmware.

WARNING: You won't be able to connect your Jade to Liana if you choose "QrCode" mode when setting up
your Jade. This is because in this mode the Jade refuses to communicate through USB.

WARNING: the network cannot be changed after setting up the device without a factory reset. The
network is set at the same time as the PIN.

It is sometimes useful to change the network without a factory reset, such as when testing the
device and/or Liana. In this case the "Temporary signer" mode may be used. The network can be reset
by simply disconnecting and reconnecting it. If using this mode, we advise you to first choose the
network in the Liana installer before setting up the network on your Jade.

See the [Blockstream Jade page](https://docs.lianawallet.com/devices/jade/) of the Liana
documentation for a guide to each model.

## [Krux](https://github.com/selfcustody/krux)

The firmware supports Miniscript in both P2WSH and Taproot descriptors.

See the [Krux documentation](https://selfcustody.github.io/krux/getting-started/usage/navigating-the-main-menu/#wallet-descriptor) for usage.

Miniscript support was introduced in
[v25.03.0](https://github.com/selfcustody/krux/releases/tag/v25.03.0).

NOTE: Krux devices will not be detected by Liana; you use it by exporting the
PSBT from Liana to an SD card, signing on the device, and importing the signed PSBT back.

See the [Krux page](https://docs.lianawallet.com/devices/krux/) of the Liana documentation for a
guide to the Maix Amigo, and [Sign
air-gapped](https://docs.lianawallet.com/guides/air-gapped-signing/) for the SD card round trip.
