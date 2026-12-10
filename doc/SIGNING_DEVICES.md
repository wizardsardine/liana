# Signing devices

> [!NOTE]
> This file is a copy of the [Liana documentation](https://docs.lianawallet.com/). Do not edit it: [`contrib/doc/README.md`](../contrib/doc/README.md) says how to update it. Its text is under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

Find your signing device, check its firmware, and register the Liana descriptor on it.

Source: https://docs.lianawallet.com/devices/

## Check that Liana supports your device

Read the column of your wallet type. Liana creates a Taproot (P2TR) wallet
unless you select **Segwit** under **Descriptor type** when you create it, for a
Segwit (P2WSH) wallet.

| Device | Models | Segwit (P2WSH) | Taproot (P2TR) | Connection | Liana |
| --- | --- | --- | --- | --- | --- |
| [Ledger](https://docs.lianawallet.com/devices/ledger/) | Nano S Plus, Nano X, Stax, Flex, Nano Gen5 | Bitcoin app 2.1.2 or later | Bitcoin app 2.2.1 or later | USB | [0.1](https://docs.lianawallet.com/changelog/0.1/) |
| [Coldcard](https://docs.lianawallet.com/devices/coldcard/) | Mk4, Mk5, Q | Edge firmware 6.2.1 or later ([Weak seeds before 6.6.0](https://docs.lianawallet.com/devices/coldcard/#what-is-specific-to-coldcard)) | Edge firmware 6.3.3 or later ([Weak seeds before 6.6.0](https://docs.lianawallet.com/devices/coldcard/#what-is-specific-to-coldcard)) | USB, SD card | [5.0](https://docs.lianawallet.com/changelog/5.0/) |
| [BitBox](https://docs.lianawallet.com/devices/bitbox/) | BitBox02, BitBox02 Nova | 9.15.0 or later | 9.21.0 or later | USB | [3.0](https://docs.lianawallet.com/changelog/3.0/) |
| [Blockstream Jade](https://docs.lianawallet.com/devices/jade/) | Jade Classic, Jade Plus, Jade Core | 1.0.30 or later | Not supported | USB | [6.0](https://docs.lianawallet.com/changelog/6.0/) |
| [Specter DIY](https://docs.lianawallet.com/devices/specter-diy/) | Specter DIY | 1.8.0 or later | 1.9.0 or later | USB | [0.1](https://docs.lianawallet.com/changelog/0.1/) |
| [Krux](https://docs.lianawallet.com/devices/krux/) | Maix Amigo and other Krux devices | 25.03.0 or later | 25.03.0 or later | SD card | [11.0](https://docs.lianawallet.com/changelog/11.0/) |

- **Taproot:** Every key of a Taproot wallet needs a device that supports it.
  [Pick the descriptor type](https://docs.lianawallet.com/guides/choose-a-policy/#pick-the-descriptor-type)
  shows what Liana does with a key whose device does not.
- **A device not in the table:** Liana needs a device that implements
  [Miniscript](https://docs.lianawallet.com/learn/miniscript/) descriptors. Ask its manufacturer whether it
  does.

## How each device connects

Devices reach Liana in one of two ways:

- **USB:** Ledger, Coldcard, BitBox, Blockstream Jade and Specter DIY. Liana
  uses the device while it is connected and unlocked, and a Ledger only once
  its Bitcoin app is open.
- **SD card:** Coldcard and Krux. A Coldcard works over USB, and from
  Liana 11.0 also from an SD card, if you prefer not to connect it to the
  computer. A Krux works only from an SD card. Without a USB connection, Liana
  does not detect the device. You move the descriptor and each transaction
  between Liana and the device as files, as
  [Sign air-gapped](https://docs.lianawallet.com/guides/air-gapped-signing/) describes.

[The Blockstream Jade page](https://docs.lianawallet.com/devices/jade/#what-is-specific-to-blockstream-jade)
shows how to keep a Jade on USB.

## Why every device needs the descriptor

Registering loads the wallet's [descriptor](https://docs.lianawallet.com/learn/descriptors/) onto the
signing device. The device then knows the whole policy, not only its own key,
and can show you the wallet's addresses. Registration also confirms that the
device can handle the policy.
[The Miniscript page](https://docs.lianawallet.com/learn/miniscript/#what-miniscript-requires-from-the-signing-device)
explains what the device does with it.

Register the descriptor on every device that holds a key of the wallet,
recovery keys included. A recovery key may sign years from now, in someone
else's hands, so registering it now tells you whether its device accepts the
wallet.

![Liana's Register descriptor step, with the descriptor template, keys @0 and @1, and a connected Ledger listed under Select signing device to register descriptor on.](https://docs.lianawallet.com/images/devices/index/register-descriptor-step.webp)

*Liana adds this step when a key of the new wallet comes from a signing device.*

Keep the backup that [Back up your wallet](https://docs.lianawallet.com/get-started/back-up/) describes, even
for a wallet registered on every device, as
[Where each device keeps the registration](https://docs.lianawallet.com/learn/descriptor-registration/#where-each-device-keeps-the-registration)
explains.

## Why you check on the device's screen

The computer that runs Liana can be compromised. Malware can show you an
address that is not yours, or change a payment before you approve it. The
screen of the signing device is your independent check. See
[The computer running Liana is compromised](https://docs.lianawallet.com/learn/threat-model/#the-computer-running-liana-is-compromised).

- **Registration:** The device shows the policy. The keys and the timelock on
  its screen are the ones that count, not the ones in Liana.
- **Receive address:** Liana asks a device connected over USB to display the
  address. It cannot ask a Specter DIY or a device on an SD card.
- **Transaction:** Read the destination address and the amount on the device
  before you approve.

![Two pages of a Ledger Nano S Plus screen, Wallet policy (1/2) and (2/2), showing a descriptor template that ends with older(52596).](https://docs.lianawallet.com/images/devices/index/register-on-ledger.webp)

*Read the wallet policy on the device, timelock included, before you approve it. In this example, the Nano S Plus shows it over two pages.*

> [!CAUTION]
> **The device shows something different?**
>
> Reject on the device. Do not share that address or broadcast that
> transaction until you know why the two screens disagree.

## Use MVMS

When a spending path needs several keys, we at Wizardsardine recommend taking
them from different manufacturers, to build what is called a
[multi-vendor multisig](https://docs.lianawallet.com/learn/glossary/#multi-vendor-multisig-mvms) (MVMS).
A flaw in one manufacturer's firmware then exposes a single key, which stays
short of the threshold. A path with one key gets no such protection. See
[A multi-vendor multisig (MVMS) contains the risk](https://docs.lianawallet.com/learn/threat-model/#a-multi-vendor-multisig-mvms-contains-the-risk).

## Open your device's page

- [Ledger](https://docs.lianawallet.com/devices/ledger/): Nano S Plus, Nano X, Stax, Flex and Nano Gen5, over USB.
- [Coldcard](https://docs.lianawallet.com/devices/coldcard/): Mk4, Mk5 and Q, over USB or an SD card.
- [BitBox](https://docs.lianawallet.com/devices/bitbox/): BitBox02 and BitBox02 Nova, over USB.
- [Blockstream Jade](https://docs.lianawallet.com/devices/jade/): Jade Classic, Jade Plus and Jade Core, over USB.
- [Specter DIY](https://docs.lianawallet.com/devices/specter-diy/): The device you assemble yourself, over USB.
- [Krux](https://docs.lianawallet.com/devices/krux/): Maix Amigo and other Krux devices, over an SD card.
- [Hot key](https://docs.lianawallet.com/devices/hot-key/): A key that Liana generates and keeps on this computer.

## Ledger

Which Ledger models work with Liana, what they need, and what is specific to a Ledger in a Liana wallet.

Source: https://docs.lianawallet.com/devices/ledger/

### You will need

|  | Ledger |
| --- | --- |
| **Models** | Nano S Plus, Nano X, Stax, Flex, Nano Gen5 |
| **Connection** | USB |
| **For a Segwit (P2WSH) wallet** | Bitcoin app 2.1.2 or later |
| **For a Taproot (P2TR) wallet** | Bitcoin app 2.2.1 or later |
| **Supported since** | [Liana 0.1](https://docs.lianawallet.com/changelog/0.1/) |
| **Source code** | [LedgerHQ/app-bitcoin](https://github.com/LedgerHQ/app-bitcoin) |

- [Nano S Plus](https://docs.lianawallet.com/devices/ledger/nano-s-plus/): Two buttons
- [Nano X](https://docs.lianawallet.com/devices/ledger/nano-x/): Two buttons
- [Stax](https://docs.lianawallet.com/devices/ledger/stax/): Touchscreen
- [Flex](https://docs.lianawallet.com/devices/ledger/flex/): Touchscreen
- [Nano Gen5](https://docs.lianawallet.com/devices/ledger/nano-gen5/): Touchscreen

### What is specific to Ledger

- **The Bitcoin app sets the floor:** The versions above are those of the
  Bitcoin app, not of the Ledger's firmware. A Taproot (P2TR) wallet needs a
  newer app than a Segwit (P2WSH) wallet. Update the app from **My Ledger** in
  Ledger Wallet (formerly Ledger Live).
- **One app per network:** The Bitcoin app signs on mainnet only, and
  **Bitcoin Test** on the test networks only. On signet, testnet, or regtest,
  install and open **Bitcoin Test** instead.
- **Ledger Wallet stays closed:** Quit it before you use the Ledger in Liana.
  Other programs can interfere with the connection.
- **Registration before use:** Liana does not sign with a Ledger until you
  [register](https://docs.lianawallet.com/learn/glossary/#register) the descriptor on it. The Ledger shows
  the wallet as an account named `Liana-` followed by the descriptor's
  checksum, such as `Liana-9vd7f8xn`. Liana keeps the proof of registration
  with the wallet.

### Known limitations

- Liana connects to a Ledger over USB only, never over Bluetooth or NFC. Keep
  the cable connected for every registration, address check, and signature.
- Liana shows every Ledger model as `ledger` with its fingerprint. With several
  Ledgers, tell them apart by fingerprint or by the alias you gave the key.
- The Bitcoin app accepts at most 15 different keys in one wallet, and 10
  before its version 2.4.0.
- Bitcoin app 2.5.1 reserves 1,024 bytes for the wallet policy on the Nano X,
  against 1,536 on the other models. Ledger's code notes that this "might
  reject some very large policies". Register the descriptor on a Nano X before
  you send bitcoin to the wallet, so a refusal shows up while you can still
  change the wallet.
- The battery of the Nano X cannot be replaced. A Nano X with a flat or worn
  battery still works on the USB cable. For a Nano X in long storage, Ledger
  advises a full charge every few months.
- The Ledger shows each payment and the fee, never the change that returns to
  the wallet. Check the change in Liana before you sign.
- On regtest, the Ledger shows each address with the `tb1` prefix, while Liana
  shows the same address with `bcrt1`.

### Fix common problems

| Symptom | Fix |
| --- | --- |
| Liana does not list the Ledger. | Follow [Fix device detection](https://docs.lianawallet.com/guides/troubleshooting/device-not-detected/). |
| `Connection error` (`Please open the app on device`) next to the Ledger. | Unlock the Ledger and open the Bitcoin app. |
| `Install firmware version 2.1.0 or later` (`Device version not supported, upgrade to version > 2.1.0`) | Update the Bitcoin app to the version in the table above. |
| `Update firmware to … or later to use Taproot.` on the key, in the installer | Update the Bitcoin app to the Taproot version in the table above, or select **Segwit** as [Pick the descriptor type](https://docs.lianawallet.com/guides/choose-a-policy/#pick-the-descriptor-type) shows. |
| Reading the key, registering, or signing fails. | Open the app for the wallet's network: **Bitcoin** or **Bitcoin Test**. |
| `The wallet descriptor is not registered on the device.` | Register the descriptor, as your model's page shows. |
| You rejected on the Ledger by mistake. | Select the Ledger again in Liana. |

## Coldcard

Which Coldcard models and firmware work with Liana, what to know before you use one, and how to fix common problems.

Source: https://docs.lianawallet.com/devices/coldcard/

### You will need

|  | Coldcard |
| --- | --- |
| **Models** | Mk4, Mk5, Q |
| **Connection** | USB, or SD card from Liana 11.0 |
| **For a Segwit (P2WSH) wallet** | Edge firmware 6.2.1 or later |
| **For a Taproot (P2TR) wallet** | Edge firmware 6.3.3 or later |
| **Supported since** | [Liana 5.0](https://docs.lianawallet.com/changelog/5.0/) |
| **Source code** | [Coldcard/firmware](https://github.com/Coldcard/firmware) |

- [Mk4](https://docs.lianawallet.com/devices/coldcard/mk4/): Keypad
- [Mk5](https://docs.lianawallet.com/devices/coldcard/mk5/): Keypad
- [Q](https://docs.lianawallet.com/devices/coldcard/q/): Keyboard

- **Connection:** A USB data cable, or a microSD card for every exchange.

### What is specific to Coldcard

Liana needs Coldcard's
[Edge firmware](https://github.com/Coldcard/firmware#long-lived-branches), for
now the only Coldcard firmware that
supports [Miniscript](https://docs.lianawallet.com/learn/glossary/#miniscript). Edge versions end in `X` on
the Mk4 and Mk5, and in `QX` on the Q.

> [!WARNING]
> **Edge is Coinkite's preview firmware**
>
> Coinkite writes that Edge "has not been qualified and tested to the same
> standard as a normal release". Its release notes add "DO NOT use for large
> Bitcoin amounts".

> [!CAUTION]
> **Your Coldcard generated its seed phrase before the July 2026 fix?**
>
> Seed phrases generated on a Mk4 or Mk5 before 5.6.0 or Edge 6.6.0X, or on a Q
> before 1.5.0Q or Edge 6.6.0QX, have very little entropy and can be found by
> brute force. An update does not repair them. Generate a new seed phrase on the
> updated Coldcard, build a new Liana wallet with it, and move your coins there.
> Read
> [Wizardsardine's article on the Coldcard flaw](https://wizardsardine.com/blog/coldcard-rng-vulnerability/)
> before you start.

On every model:

- **USB starts off:** A Coldcard turns off its USB port during setup. Turn it
  back on before you connect it to Liana.
- **Refresh-only key:** Coldcard's spending policy can let a Coldcard
  [refresh](https://docs.lianawallet.com/guides/refresh-coins/) your coins while it refuses any payment
  out of the wallet. Your model's page shows how to set it up.

### Known limitations

- **Standard firmware:** For now, it has no Miniscript. Liana refuses a
  Coldcard that runs it, and lists it with
  **Install firmware version Edge firmware v6.2.1 or later**. No Q build
  carries that number, so on a Q install the latest `QX` build.
- **One wallet name for USB:** Over USB, Liana asks the Coldcard for the wallet
  `Liana-<checksum>`, with a capital L. A wallet registered from a file takes
  the file's name, so save the descriptor file as `Liana-<checksum>.txt`. A
  wallet imported from `liana-<checksum>.txt` fails over USB with
  `Miniscript wallet not found` until you rename it under **Settings** >
  **Multisig/Miniscript**.
- **Address display over USB:** It needs Edge 6.2.2X or later on the Mk4 and
  Mk5. Every QX build of the Q has it.
- **No registration check:** Liana does not warn you when a Coldcard lacks the
  descriptor. Register it before you receive bitcoin.
- **Spending policy:** It restricts the Coldcard, not the wallet. Neither Liana
  nor Bitcoin Script enforces it, so the same seed phrase on another device
  signs without any restriction. Once active, it applies on every spending
  path, so the Coldcard cannot pay out through a recovery path either. It also
  hides **Settings** and blocks new registrations over USB.
- **No QR or NFC transfers on the Q:** Liana 16.0 shows no QR code for a
  descriptor or a PSBT, and does not use NFC. With Liana, the Q's scanner only
  checks addresses and whitelists them.
- **Address check range on the Q:** The QR address check covers the first 764
  receive and 764 change addresses of each wallet.

### Fix common problems

| Symptom | Fix |
| --- | --- |
| Liana does not list the Coldcard | Unlock it, use a data cable, and set **Settings** > **Hardware On/Off** > **USB Port** to **Default On**. See [Fix device detection](https://docs.lianawallet.com/guides/troubleshooting/device-not-detected/). |
| **Install firmware version Edge firmware v6.2.1 or later** (**Device version not supported, upgrade to version > Edge firmware v6.2.1**) | Install the Edge firmware, as your model's page describes. |
| `Update firmware to … or later to use Taproot.` on the key, in the installer | Install or update the Edge firmware to the Taproot version in the table above, or select **Segwit** as [Pick the descriptor type](https://docs.lianawallet.com/guides/choose-a-policy/#pick-the-descriptor-type) shows. |
| An error that mentions `Miniscript wallet not found` | Rename the wallet `Liana-<checksum>` in **Settings** > **Multisig/Miniscript**. |
| **Spending Policy violation.** | The transaction breaks the Coldcard's spending policy, such as a payment off its whitelist. |

## BitBox

Which BitBox models work with Liana, how they connect, and what differs from other signing devices.

Source: https://docs.lianawallet.com/devices/bitbox/

### You will need

|  | BitBox |
| --- | --- |
| **Models** | BitBox02, BitBox02 Nova |
| **Connection** | USB |
| **For a Segwit (P2WSH) wallet** | 9.15.0 or later |
| **For a Taproot (P2TR) wallet** | 9.21.0 or later |
| **Supported since** | [Liana 3.0](https://docs.lianawallet.com/changelog/3.0/) |
| **Source code** | [BitBoxSwiss/bitbox02-firmware](https://github.com/BitBoxSwiss/bitbox02-firmware) |

- [BitBox02](https://docs.lianawallet.com/devices/bitbox/bitbox02/): Multi and Bitcoin-only, from Liana 3.0
- [BitBox02 Nova](https://docs.lianawallet.com/devices/bitbox/bitbox02-nova/): Multi and Bitcoin-only, from Liana 12.0

### What is specific to BitBox

- **One program at a time:** Liana reaches the BitBox only while the BitBoxApp
  is closed.
- **A pairing code:** The first time a BitBox connects to a Liana installation,
  both show the same code of four groups of five characters. Liana saves the
  pairing on this computer. It asks again after you delete the Liana data
  directory, or after the BitBox forgets it. The BitBox remembers its last five
  paired programs.
- **One name for both models:** Liana lists either model as `bitbox02`
  followed by its fingerprint, and as `Bitbox02` followed by the firmware
  version when you add a key. Tell two BitBox devices apart by their
  fingerprints.
- **A named registration:** The BitBox shows an address or signs only for a
  registered descriptor, which it names `Liana-` followed by the descriptor's
  checksum. The policy shows each timelock as `older(` and a block count.
- **A locktime screen:** When you sign, the BitBox usually shows
  `Locktime on block:` with a height close to the current block. Liana sets it
  against fee sniping. It is not a recovery timelock.

> [!CAUTION]
> **The microSD card does not back up the descriptor**
>
> The BitBox stores only a hash of the policy and its name. Its microSD backup
> holds its key, unencrypted, and nothing about the wallet. Store the card as
> carefully as a written seed phrase, and keep a descriptor backup, as
> [Where each device keeps the registration](https://docs.lianawallet.com/learn/descriptor-registration/#where-each-device-keeps-the-registration)
> explains.

### Known limitations

- **Taproot:** A Taproot wallet needs the firmware version in the table above.
- **USB only:** Liana has no QR code or microSD card flow for a BitBox, and
  never uses the Nova's Bluetooth.
- **20 keys per policy:** The BitBox refuses a policy with more keys.
- **25 registrations per BitBox:** Liana wallets and multisig accounts share
  these slots.
- **Regtest:** Liana presents every test network to the BitBox as testnet. On
  regtest, the BitBox shows a `tb1` address while Liana shows `bcrt1`.

### Fix common problems

| Symptom | Fix |
| --- | --- |
| Liana does not list the BitBox. | Quit the BitBoxApp, unlock the BitBox, and try another cable. On Linux, install the [udev rules](https://docs.lianawallet.com/guides/troubleshooting/device-not-detected/#give-liana-access-to-usb-devices-on-linux). |
| Liana keeps showing `Locked, check code:`. | Compare the code, then confirm the pairing on the BitBox. |
| Liana asks for a pairing code again. | Compare and confirm again. The BitBox forgets the oldest of its five paired programs. |
| The warning icon's tooltip reads `The wallet descriptor is not registered on the device.` | Go to **Settings** > **Wallet**, select **Register on device**, and register this BitBox. |
| Liana shows `This signing device is not related to this Liana wallet.` | This BitBox holds none of the wallet's keys. Connect the one you added. |
| The installer shows `Update firmware to … or later to use Taproot.` on the key, or an error contains `firmware version >=9.15.0 required`. | Update the firmware in the BitBoxApp. |

[Fix device detection](https://docs.lianawallet.com/guides/troubleshooting/device-not-detected/) covers
the other cases.

## Blockstream Jade

The Jade models Liana works with, what differs with a Jade, and how to fix common problems.

Source: https://docs.lianawallet.com/devices/jade/

Liana talks to every Jade model over its USB cable, never over QR codes or
Bluetooth.

### You will need

|  | Blockstream Jade |
| --- | --- |
| **Models** | Jade Classic, Jade Plus, Jade Core |
| **Connection** | USB |
| **For a Segwit (P2WSH) wallet** | 1.0.30 or later |
| **For a Taproot (P2TR) wallet** | Not supported |
| **Supported since** | [Liana 6.0](https://docs.lianawallet.com/changelog/6.0/) |
| **Source code** | [Blockstream/Jade](https://github.com/Blockstream/Jade) |

- [Jade Classic](https://docs.lianawallet.com/devices/jade/jade/): Camera and battery
- [Jade Plus](https://docs.lianawallet.com/devices/jade/jade-plus/): Larger screen, camera and battery
- [Jade Core](https://docs.lianawallet.com/devices/jade/jade-core/): No camera or battery

### What is specific to Blockstream Jade

- **USB, not QR Mode:** A Jade Classic or Jade Plus session opened in
  **QR Mode**, with **QR PIN Unlock** or **Scan SeedQR**, refuses USB, so Liana
  cannot use it. Select **USB** when the Jade asks how it connects.
- **Network locked after the PIN:** The first time an app unlocks the Jade after
  you set the PIN, the Jade locks itself to that app's network: mainnet, or the
  test networks. Liana unlocks it on the network of the wallet or installer that
  is open. Afterwards, only a factory reset or another wipe of its wallet
  changes the network. So does the **Network** setting of a **QR PIN Unlock**
  session on a Jade Classic or Jade Plus.
- **Temporary Signer for tests:** A **Temporary Signer** has no PIN and needs no
  PIN server. The Jade forgets it and its network when it turns off or
  restarts. Each model's page shows how to sign with one.
- **Unlock through a PIN server:** Liana relays each unlock to the PIN server
  the Jade names, Blockstream's by default. The computer needs internet access.
- **Wallet name on the Jade:** Liana registers the descriptor under the name
  `Liana-` followed by the eight characters that end the descriptor, after the
  `#`.
- **No firmware check:** Liana does not check the Jade's firmware version.
  Before you unlock the Jade, read its version in the bottom-right corner of
  its home screen and compare it with the table above.

![Settings > Wallet in Liana, with the end of the descriptor after the # and the Register on device button.](https://docs.lianawallet.com/images/devices/jade/wallet-descriptor-checksum.webp)

*The eight characters after the # end the descriptor. The Jade names the wallet Liana- followed by them.*

### Known limitations

- **USB Storage menu:** Liana does not use the **USB Storage** menu of the Jade
  Plus.
- **No battery on the Jade Core:** The Jade Core turns off when you unplug it,
  and a temporary signer goes with it.
- **No Taproot:** The Jade signs a Taproot input only through its key path,
  with no script. A Liana Taproot wallet always has scripts.
- **16 registered wallets:** The Jade stores 16 registered descriptors at most.
  Delete old ones under **Options** > **Wallet** > **Registered Wallets**.
- **Descriptor size:** The Jade accepts at most 15 keys and a policy template of
  511 characters.

### Fix common problems

> [!CAUTION]
> **A factory reset erases the key**
>
> Before you reset a Jade, check that you have its seed phrase. Without it, any
> bitcoin that only this key can spend is lost.

| Symptom | Fix |
| --- | --- |
| Liana does not list the Jade | Quit any other program connected to the Jade, such as the Blockstream app. Liana needs the USB connection alone. |
| The Jade leaves Liana's list after you enter the PIN | Liana could not reach the PIN server. Connect the computer to the internet, then reconnect the Jade. |
| `Wrong network in device settings`, or `The device is configured on the wrong network` in the **Select key source** window | The Jade is locked to another network. Use a **Temporary Signer** to test, or factory reset the Jade and set it up again. |
| `Already have maximum number of descriptor wallets` | Delete an old registration under **Options** > **Wallet** > **Registered Wallets**. |
| `This device doesn't support Taproot. Switch to Segwit or use another device.` | Select **Segwit** when you create the wallet, as [Pick the descriptor type](https://docs.lianawallet.com/guides/choose-a-policy/#pick-the-descriptor-type) shows. |

[Fix device detection](https://docs.lianawallet.com/guides/troubleshooting/device-not-detected/) covers the
other statuses.

## Specter DIY

What Liana supports on the Specter DIY you build yourself, what it cannot do with it, and how to fix common problems.

Source: https://docs.lianawallet.com/devices/specter-diy/

Liana talks to the Specter DIY over USB and cannot ask it to display an
address.

### You will need

|  | Specter DIY |
| --- | --- |
| **Models** | Specter DIY |
| **Connection** | USB |
| **For a Segwit (P2WSH) wallet** | 1.8.0 or later |
| **For a Taproot (P2TR) wallet** | 1.9.0 or later |
| **Supported since** | [Liana 0.1](https://docs.lianawallet.com/changelog/0.1/) |
| **Source code** | [cryptoadvance/specter-diy](https://github.com/cryptoadvance/specter-diy) |

- [Specter DIY build](https://docs.lianawallet.com/devices/specter-diy/build/)

- **Connection:** USB, through the board's micro-USB port.

### What is specific to Specter DIY

- **USB off by default:** Liana sees the Specter DIY only after you turn on
  **USB communication** under its **Device settings** and restart it.
- **Address check by QR code:** In the **Verify address** window, Liana shows
  a QR code for the Specter DIY under **Other options**. The Specter DIY scans
  it with its QR scanner, an optional part of the build.
- **Wallet name on the Specter DIY:** Liana registers the descriptor as
  `Liana-<checksum>`. Look for that name under **Wallets** on the Specter DIY.
- **Firmware updates:** An old Specter DIY needs a stop on the way, as
  [Update the firmware](https://docs.lianawallet.com/devices/specter-diy/build/#update-the-firmware) shows.
- **Simulator:** Liana detects the
  [Specter DIY simulator](https://github.com/cryptoadvance/specter-diy/blob/master/docs/simulator.md)
  on the same computer as `specter-simulator`.

![Liana's Verify address window with a Specter DIY entry marked by a warning, its tooltip, and Other options expanded to Show QR code.](https://docs.lianawallet.com/images/devices/specter-diy/specter-verify-address-options.webp)

*Liana cannot ask a Specter DIY to display an address, so it offers a QR code under Other options.*

### Known limitations

- **No firmware check:** Liana cannot read the firmware version of a Specter
  DIY. It does not block a Taproot wallet on a firmware below the floor in the
  table.
- **No registration check:** Liana cannot tell whether a Specter DIY holds the
  wallet, and never marks one `Registered` under **Settings**.
- **USB only:** Liana reaches a Specter DIY over USB, although the Specter DIY
  project recommends QR codes or the SD card. The address QR code is the only
  one Liana shows for a Specter DIY.
- **Physical protection:** The board's microcontroller alone protects the key,
  unless you store it on a smartcard through a Specter Shield.

### Fix common problems

| Symptom | Fix |
| --- | --- |
| Liana does not list the Specter DIY | Turn on **USB communication** and restart the Specter DIY. Unlock it and load the key. Use the micro-USB port and a data cable. On Linux, install the udev rules and join the `dialout` group. |
| Registration fails, and the error details include `Some keys don't belong to the <network> network!` | Switch the Specter DIY to the wallet's network, then register again. |
| Registration fails, and the error details include `Wallet with this descriptor already exists` | This Specter DIY already holds the wallet. You have nothing to do. |
| The Specter DIY shows `Can't verify address with unknown index` | You scanned the **Show QR code** of the **Address** window. Scan the one under **Other options** in **Verify address**. |
| The Specter DIY shows `Can't find wallet owning address` | Register the descriptor on this Specter DIY and check its network. If it still fails, do not use the address. |
| Liana shows `This signing device is not part of this spending path.` | This Specter DIY holds a key of this wallet, but none for the path the transaction spends from. Connect the one that does. |

[Fix device detection](https://docs.lianawallet.com/guides/troubleshooting/device-not-detected/) covers the
other detection problems.

## Krux

Sign for a Liana wallet with Krux, with a microSD card in place of a cable.

Source: https://docs.lianawallet.com/devices/krux/

Krux is open-source firmware that turns off-the-shelf devices, such as the
Maix Amigo, into signing devices. Liana never detects a Krux.

### You will need

|  | Krux |
| --- | --- |
| **Models** | Maix Amigo and other Krux devices |
| **Connection** | SD card only. Liana does not detect a Krux. |
| **For a Segwit (P2WSH) wallet** | 25.03.0 or later |
| **For a Taproot (P2TR) wallet** | 25.03.0 or later |
| **Supported since** | [Liana 11.0](https://docs.lianawallet.com/changelog/11.0/) |
| **Source code** | [selfcustody/krux](https://github.com/selfcustody/krux) |

- [Maix Amigo](https://docs.lianawallet.com/devices/krux/maix-amigo/)

Krux runs on other devices too, listed in the
[Krux parts list](https://selfcustody.github.io/krux/parts/).

- **Connection:** A microSD card, formatted FAT32 on an MBR partition table,
  that both the computer and the Krux can read.

### What is specific to Krux

- **Files, never a cable:** Liana writes the descriptor and each PSBT to the
  card, and reads the Krux's key file and signed PSBTs from it. Liana does not
  show or read a PSBT or descriptor as a QR code.
- **Miniscript before the key:** Set the Krux's policy type to Miniscript before
  you export its key. The key then uses the path `m/48h/0h/0h/2h` on mainnet.
  With the default single-sig policy, the Krux cannot load the wallet's
  descriptor later.
- **The Krux forgets the descriptor:** It keeps a loaded descriptor only until
  it turns off, and keeps no seed phrase unless you store one. Load it again
  each session, before you sign or check an address.
- **Addresses by QR code:** Liana cannot ask a Krux to display an address. The
  Krux scans the address QR code that Liana shows, and checks that the address
  belongs to the wallet.
- **Segwit (P2WSH) and Taproot (P2TR):** Krux loads both kinds of Liana
  descriptor, and shows the policy with `older(…)` and the block count of each recovery path.

![Krux screen on a Maix Amigo listing keys A and B with fingerprint, path and shortened xpub, then the policy or\_d(pk(A), and\_v(v:pkh(B), older(52596))) above the Load? question.](https://docs.lianawallet.com/images/devices/krux/krux-descriptor-policy.webp)

*The Krux shows a letter for each key, then the policy with the block count of the recovery path in older(52596).*

### Known limitations

- **No registration check:** Liana cannot tell whether a Krux has the
  descriptor loaded.
- **No QR signing with Liana:** Liana reads no QR code, so Krux's
  **Sign to QR code** does not work with Liana.
- **Experimental label:** Krux calls its Miniscript policy type
  **Miniscript (Experimental)**.
- **No feerate:** For a Liana wallet, the Krux shows the fee and its percentage
  of the outputs, but no feerate.
- **No secure element:** Krux protects a stored seed phrase with encryption
  only.
- **Maix Amigo no longer sold:** The Maix Amigo is discontinued. Krux still
  releases firmware for it.
- **Maix Amigo screen variants:** Some Amigo screens have mirrored X
  coordinates, and others show colors differently. Krux has settings to correct
  both, as the
  [Maix Amigo page](https://docs.lianawallet.com/devices/krux/maix-amigo/#fix-common-problems) shows.

### Fix common problems

| Symptom | Fix |
| --- | --- |
| Liana lists no Krux | Expected. Move files by microSD card instead. |
| The Krux does not detect the card | Format it FAT32 on an MBR partition table. Test it in **Tools** > **Device Tests** > **Check SD Card**. |
| The Krux does not list the descriptor file | It lists only `.txt` and `.json` files. Export `liana-<checksum>.txt`, as [Register the descriptor](https://docs.lianawallet.com/devices/krux/maix-amigo/#register-the-descriptor) shows. |
| Liana shows `Xpub is for another network` | Under **Customize** > **Network**, select **Mainnet** or **Testnet** to match the wallet, then export the key again. |
| The Krux shows `Invalid wallet:` with `xpub not a miniscript cosigner` | The loaded seed phrase, passphrase or derivation path matches no key of the wallet. Compare the fingerprints. If they match, enter the path written before your key in the descriptor under **Wallet** > **Customize** > **Derivation Path**, with `m/` in front and `h` in place of each `'`. |
| The Krux warns `Wallet output descriptor not found.` before signing | Select **No** at **Proceed?**, load the descriptor, then open the PSBT again. |

For an error in Liana during the import, see
[Sign air-gapped](https://docs.lianawallet.com/guides/air-gapped-signing/#fix-a-failed-import).
