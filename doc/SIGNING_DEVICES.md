# Signing devices

Documentation related to signing devices. It is required signers support Miniscript descriptors.

The connection to the signing devices is implemented in [another
repository](https://github.com/wizardsardine/async-hwi).

A signing device that is never connected and exchanges QR codes instead is covered by
[QR_EXCHANGE.md](QR_EXCHANGE.md).


## [Specter DIY](https://github.com/cryptoadvance/specter-diy)

Version 1.5.0 and above of the firmware is supported for use in P2WSH descriptors.

For use in Taproot descriptors you should use version 1.9.0 or higher.

## [Ledger](https://github.com/LedgerHQ/app-bitcoin-new)

The Bitcoin application is supported for use in P2WSH and Taproot descriptors starting with version
2.6.0.

Version 2.2.10 is also accepted: it is the last version available on end-of-life Ledger devices,
which no longer receive updates. Liana warns before signing with such a device and you should plan
to replace it. Any other version older than 2.6.0 is refused.

## [BitBox02](https://github.com/digitalbitbox/bitbox02-firmware)

Version 9.15.0 of the firmware is supported for use in P2WSH descriptors.
Version 9.21.0 of the firmware is supported for use in Taproot descriptors.

## [Coldcard](https://github.com/Coldcard/firmware)

Support for use in both P2WSH and Taproot descriptors has only been released in Beta as of this
writing. It is only supported by the [Edge
firmware](https://github.com/Coldcard/firmware?tab=readme-ov-file#long-lived-branches).
For use in Taproot descriptors you should use version 6.3.3 or higher.

WARNING: Coinkite disclosed (July 2026) a firmware flaw that reduced generated-seed entropy on Coldcard Mk2/Mk3 (firmware 4.0.1-4.1.9) and Mk4/Mk5/Q before their fixed firmware. If your seed was generated on-device with fewer than 50 independent dice rolls, update to fixed firmware, generate a new seed and move your funds. See the advisory: https://blog.coinkite.com/coldcard-mk3-seed-generation-warning/ and Wizardsardine's Liana-specific write-up: https://wizardsardine.com/blog/coldcard-rng-vulnerability/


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

## [Krux](https://github.com/selfcustody/krux)

The firmware supports Miniscript in both P2WSH and Taproot descriptors.

See the [Krux documentation](https://selfcustody.github.io/krux/getting-started/usage/navigating-the-main-menu/#wallet-descriptor) for usage.

Miniscript support was introduced in
[v25.03.0](https://github.com/selfcustody/krux/releases/tag/v25.03.0).

NOTE: Krux devices will not be detected by Liana; you use it by exporting the
PSBT from Liana to an SD card, signing on the device, and importing the signed PSBT back.
