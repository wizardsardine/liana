# Recover without Liana

> [!NOTE]
> This file is a copy of the [Liana documentation](https://docs.lianawallet.com/). Do not edit it: [`contrib/doc/README.md`](../contrib/doc/README.md) says how to update it. Its text is under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

Sweep a Liana wallet with Bitcoin Core, and sign it with a Coldcard, a Krux or your key's seed phrase.

Source: https://docs.lianawallet.com/guides/recovery/recover-with-bitcoin-core/

If you cannot use Liana when the time comes to recover the wallet, or if Liana
no longer exists, you can still recover it with Bitcoin Core.

## You will need

- **The descriptor:** The whole line, from `wsh(` or `tr(` to the eight
  characters after `#`. If you do not have it, see
  [Find the descriptor](https://docs.lianawallet.com/guides/recovery/lost-descriptor/).
- **[Bitcoin Core](https://bitcoincore.org/en/download/) 29.0 or later:**
  Synchronized, with every block since the wallet received its first coin.
  With versions 25.0 to 28.x, split the descriptor in two, as the accordion in
  [Import the descriptor](#import-the-descriptor) shows. A pruned Bitcoin Core,
  such as the one Liana installs, keeps only the latest blocks, so use one that
  is not pruned.
- **A key of the path you spend:** A Coldcard or a Krux with the descriptor
  loaded, as the [Coldcard](https://docs.lianawallet.com/devices/coldcard/) and [Krux](https://docs.lianawallet.com/devices/krux/)
  pages describe, and an SD card that both the device and the computer can
  read. As a last resort, the seed phrase of the key works too, as
  [Sign with the seed phrase in Bitcoin Core](#sign-with-the-seed-phrase-in-bitcoin-core)
  shows.
- **A destination address:** An address of a wallet you control, checked on
  that wallet's signing device.

> [!TIP]
> **Your key is not on a Coldcard or a Krux?**
>
> Sign in Liana instead, with
> [Recover in Liana](https://docs.lianawallet.com/guides/recovery/spend-with-recovery-path/). A Ledger or a
> BitBox02 signs for a Liana wallet only once the wallet is registered on it.
> Bitcoin Core reaches them through
> [HWI](https://github.com/bitcoin-core/HWI), which cannot pass that
> registration on. If you hold that key as a seed phrase, restore it on a
> Coldcard or a Krux, as
> [Restore the seed phrase on a Coldcard or a Krux](#restore-the-seed-phrase-on-a-coldcard-or-a-krux)
> shows. As a last resort, sign with it in Bitcoin Core, as
> [Sign with the seed phrase in Bitcoin Core](#sign-with-the-seed-phrase-in-bitcoin-core)
> shows.

The commands run on mainnet, in a Linux or macOS terminal. To rehearse on
signet, add `-signet` after `bitcoin-cli`.

<details>
<summary>You use Windows, or no terminal?</summary>

Enter the same commands in Bitcoin Core's own console. In the Bitcoin Core
window, select **Window** > **Console**. Leave out `bitcoin-cli` and every
option that starts with `-`. When Bitcoin Core has several wallets loaded,
first select the wallet that `-rpcwallet` names, for example `liana_recovery`,
in **Wallet:**.

</details>

## Import the wallet

### Create a watch-only wallet

```bash
bitcoin-cli createwallet liana_recovery true
```

`true` disables private keys, so the wallet only watches. Bitcoin Core replies
`"name": "liana_recovery"`.

### Import the descriptor

<details>
<summary>Your Bitcoin Core is 25.0 to 28.x?</summary>

These versions do not read the multipath step `<0;1>`. A Taproot wallet needs
26.0 or later. Split the descriptor into one descriptor for receive addresses
and one for change addresses, then import both with the command below, in place
of the one in this step. This step's table gives the timestamp to use.

1. Make two copies of the descriptor, without the `#` and the eight characters
   after it.
2. In the first copy, replace each multipath step with its first number:
   `<0;1>` becomes `0`, and `<2;3>` becomes `2`. In the second copy, use the
   second number: `<0;1>` becomes `1`, and `<2;3>` becomes `3`.
3. Compute the checksum of each copy:

   ```bash
   bitcoin-cli getdescriptorinfo "COPY"
   ```

   Append `#` and the value of `checksum` from the reply to the copy.

4. Import both copies in one call. The receive copy takes `"internal": false`,
   and the change copy takes `"internal": true`:

   ```bash
   bitcoin-cli -rpcclienttimeout=0 -rpcwallet=liana_recovery importdescriptors "[{\"desc\": \"RECEIVE_COPY\", \"timestamp\": 1672531200, \"active\": true, \"internal\": false, \"range\": [0, 10000]}, {\"desc\": \"CHANGE_COPY\", \"timestamp\": 1672531200, \"active\": true, \"internal\": true, \"range\": [0, 10000]}]"
   ```

   Bitcoin Core replies with `"success": true` twice, once per copy.

</details>

Replace `DESCRIPTOR` with your descriptor, checksum included. Replace
`1672531200` with the timestamp of a date before the wallet's first coin:

| Date | Timestamp |
| --- | --- |
| 1 January 2023 | `1672531200` |
| 1 January 2024 | `1704067200` |
| 1 January 2025 | `1735689600` |
| 1 January 2026 | `1767225600` |

If you do not know the date, use `1640995200`, 1 January 2022, which comes
before the first release of Liana.

```bash
bitcoin-cli -rpcclienttimeout=0 -rpcwallet=liana_recovery importdescriptors "[{\"desc\": \"DESCRIPTOR\", \"timestamp\": 1672531200, \"active\": true, \"range\": [0, 10000]}]"
```

Bitcoin Core rescans the blocks from that date before it replies, which can
take hours. `-rpcclienttimeout=0` keeps `bitcoin-cli` waiting until then.

*Reply*

```json
[
  {
    "success": true
  }
]
```

While the rescan runs, follow it from another terminal:

```bash
bitcoin-cli -rpcwallet=liana_recovery getwalletinfo
```

The `scanning` field of the reply shows the `progress`, from 0 to 1, and reads
`false` once the rescan is over. This command then shows the balance of the
wallet:

```bash
bitcoin-cli -rpcwallet=liana_recovery getbalance
```

<details>
<summary>importdescriptors says Rescan failed?</summary>

Bitcoin Core replies `"success": false`, because it lacks some blocks since
that date. Use a Bitcoin Core that is not pruned.

</details>

## Build the transaction

> [!CAUTION]
> **Check the address before you build**
>
> The transaction sends every coin you include to this one address. A mistyped
> address, or one that malware swapped on your computer, loses all of them.
> Check that it matches the address on the receiving wallet's signing device.

> [!WARNING]
> **Sweeping every coin in one transaction?**
>
> One transaction that spends several coins shows that they belong to the same
> owner. To link fewer of them, sweep them in several transactions, each with a
> few coins in `inputs`. The **Recovery path** tab shows that option. The
> primary path takes it too, without `sequence`. See [Privacy](https://docs.lianawallet.com/learn/privacy/).

In each command, replace `ADDRESS` with the destination address and `20` with
the [feerate](https://docs.lianawallet.com/learn/glossary/#feerate) you want, in sats/vbyte.

### Primary path

#### List the coins

```bash
bitcoin-cli -rpcwallet=liana_recovery listunspent
```

Bitcoin Core lists each confirmed coin with `"solvable": true`. If the list is
empty, see the accordion under these tabs.

#### Build the sweep

```bash
bitcoin-cli -rpcwallet=liana_recovery sendall "[\"ADDRESS\"]" null "unset" 20
```

`sendall` spends every coin of the wallet to the address, minus the fee.

*Reply*

```json
{
  "psbt": "cHNidP8BA…",
  "complete": false
}
```

`"complete": false` is expected, because the wallet holds no key.

### Recovery path

> [!WARNING]
> **Your wallet is a Taproot wallet?**
>
> Its descriptor starts with `tr(`. Bitcoin Core sizes the fee as if the
> Taproot key alone spent each coin. A recovery path takes more space, so the
> transaction pays less than the feerate you enter. If your wallet has two
> keys, one per path, enter a feerate a third higher than the one you want. A
> wallet with more keys or paths needs a larger margin. Check
> `effective-feerate` before you broadcast.

#### Read the timelock of your path

Find your key in the descriptor, by the fingerprint in brackets at its start,
such as `[c477fd13/48'/0'/0'/2']`. The `older(…)` next to it holds the path's
timelock in blocks, such as `older(52596)` for 52,596 blocks (about 1 year).
The commands below use `52596`. Replace it with your value.

#### List the coins the path can spend

```bash
bitcoin-cli -rpcwallet=liana_recovery listunspent 52596
```

Bitcoin Core lists only the coins with at least 52,596 confirmations, which
the path can spend now. Note the `txid` and the `vout` of each one.

*One coin, trimmed*

```json
[
  {
    "txid": "70b9b854bd23945943996daf5750a5fbe9b48953237521cf9fd6be3b5e28c932",
    "vout": 1,
    "amount": 0.20000000,
    "confirmations": 53120,
    "solvable": true
  }
]
```

#### Build the sweep

Add one `{…}` entry to `inputs` per coin, separated by commas, each with the
path's timelock as `sequence`:

```bash
bitcoin-cli -rpcwallet=liana_recovery sendall "[\"ADDRESS\"]" null "unset" 20 "{\"inputs\": [{\"txid\": \"TXID\", \"vout\": VOUT, \"sequence\": 52596}]}"
```

Without `sequence`, the transaction cannot spend through the recovery path.

*Reply*

```json
{
  "psbt": "cHNidP8BA…",
  "complete": false
}
```

---

<details>
<summary>listunspent lists no coin?</summary>

- **With `listunspent` alone:** Import the descriptor again with an earlier
  date.
- **With your timelock, such as `listunspent 52596`:** If `listunspent` alone
  lists coins, none has that many confirmations yet. Wait until one has, as
  [the Timelocks page](https://docs.lianawallet.com/learn/timelocks/) explains.

</details>

## Restore the seed phrase on a Coldcard or a Krux

Follow this section if you hold your key only as a seed phrase and have a
Coldcard or a Krux to restore it on. If a Coldcard or a Krux already holds your
key, go to [Sign on the signing device](#sign-on-the-signing-device). With no
such device,
[Sign with the seed phrase in Bitcoin Core](#sign-with-the-seed-phrase-in-bitcoin-core)
is the last resort.

The device needs the firmware that the [Coldcard](https://docs.lianawallet.com/devices/coldcard/) or
[Krux](https://docs.lianawallet.com/devices/krux/) page names.

### Write the descriptor to the SD card

Paste the descriptor into a plain text file, alone on one line, with its
checksum. Give the file a short name that ends in `.txt`, for example
`descriptor.txt`, and save it to the top level of the SD card.

The device loads the descriptor from this file. Wizardsardine does not
recommend keeping it as a backup, for privacy. Whoever reads it sees your
balance, your history and your timelocks, as
[The descriptor is private, not secret](https://docs.lianawallet.com/learn/descriptors/#the-descriptor-is-private-not-secret)
explains.

### Restore the seed phrase

* **Coldcard**

  - **A Coldcard with no seed phrase:** Select **Import Existing**, then
    **12 Words**, **18 Words** or **24 Words**, and enter the words.

    ![A Coldcard Q menu with 12 Words selected, above 18 Words, 24 Words and other ways to import a key.](https://docs.lianawallet.com/images/guides/recovery/recover-with-bitcoin-core/coldcard-import-existing.webp)

    *Import Existing opens on 12 Words, 18 Words and 24 Words. In this example, the Coldcard is a Q.*

  - **A Coldcard that holds another seed phrase:** Go to **Advanced/Tools** >
    **Temporary Seed**. If the Coldcard shows a warning, read it to its end and
    press the key it asks for. Select **Import Words**, then the number of words,
    and enter them. The main menu then shows the fingerprint of your key at the
    top, in brackets.

    ![A Coldcard Q main menu with \[73C5DA0A\] selected at the top, above Ready To Sign, and TMP.SEED 73C5DA0A in the status bar.](https://docs.lianawallet.com/images/guides/recovery/recover-with-bitcoin-core/coldcard-temporary-seed.webp)

    *With a temporary seed phrase, the fingerprint of your key heads the main menu. In this example, it is 73C5DA0A.*

  If your key has a passphrase, select **Passphrase** on the main menu, enter it
  and apply it. The Coldcard shows the fingerprint of the key with this
  passphrase, in brackets and in capital letters. Check that it matches the
  fingerprint before your key in the descriptor, such as `c477fd13` in
  `[c477fd13/48'/0'/0'/2']`, then approve.

* **Krux**

  A Krux loads a seed phrase of 12 or 24 words. With 18 words and no Coldcard,
  see
  [Sign with the seed phrase in Bitcoin Core](#sign-with-the-seed-phrase-in-bitcoin-core).

  1. Load the seed phrase and set the policy type to Miniscript, as
     [Prepare the Maix Amigo](https://docs.lianawallet.com/devices/krux/maix-amigo/#load-the-seed-phrase)
     shows. Before you tap **Load Wallet**, note the path that the Krux shows
     under the fingerprint, such as `m/48h/0h/0h/2h`.

     ![A Krux screen on a Maix Amigo showing the fingerprint 73c5da0a, Mainnet, Miniscript, the path m/48h/0h/0h/2h and No Passphrase, with Load Wallet highlighted.](https://docs.lianawallet.com/images/devices/krux/load-wallet-on-maix-amigo.webp)

     *Note the path before you tap Load Wallet. In this example, it is m/48h/0h/0h/2h.*

  2. If your key has a passphrase, tap **Wallet**, then **Passphrase**, and
     **Yes** at **Add or change wallet passphrase?**. Tap
     **Type BIP39 Passphrase**, enter the passphrase, and tap **Go**. The Krux
     shows the fingerprint of the key with this passphrase. Check that it matches
     the fingerprint before your key in the descriptor, such as `c477fd13` in
     `[c477fd13/48'/0'/0'/2']`, then tap **Yes** at **Proceed?**.
  3. Write the path in brackets before your key in the descriptor with `m/` in
     front and `h` in place of each `'`, such as `m/48h/0h/1h/2h`. If the path
     you noted is not this one, tap **Wallet**, then **Customize**, and **Yes**
     at **Proceed?**. Tap **Derivation Path**, erase the path shown with **\<**,
     enter yours, and tap **Go**, then **\< Back**.

     ![A Krux screen on a Maix Amigo titled Derivation Path, showing m/48h/0h/1h/2h above a keypad, with Go highlighted.](https://docs.lianawallet.com/images/guides/recovery/recover-with-bitcoin-core/krux-derivation-path.webp)

     *In this example, the path before my key in the descriptor is m/48h/0h/1h/2h. I enter it, then tap Go.*

### Load the descriptor on the device

Insert the SD card into the device, then load `descriptor.txt`:

* **Coldcard**

  Go to **Settings** > **Multisig/Miniscript** > **Import**. On a Q, press **1**
  to read the card. Select the file, check the policy, and approve. The
  [Mk4](https://docs.lianawallet.com/devices/coldcard/mk4/#register-the-descriptor),
  [Mk5](https://docs.lianawallet.com/devices/coldcard/mk5/#register-the-descriptor) and
  [Q](https://docs.lianawallet.com/devices/coldcard/q/#register-the-descriptor) pages show each screen.

  ![A Coldcard Q screen reading Create new miniscript wallet?, Wallet Name: descriptor, Segwit P2WSH and the policy with older(52596).](https://docs.lianawallet.com/images/guides/recovery/recover-with-bitcoin-core/coldcard-import-descriptor.webp)

  *The Coldcard names the wallet after the file and shows the policy. In this example, the timelock is 52,596 blocks.*

  If the Coldcard shows `Failed to import miniscript.`, then a line that starts
  with `My key` and ends with `missing in descriptor.`, it does not hold your key.
  Go back to the previous step, and check the words and the passphrase.

  Sign before you turn the Coldcard off. The Coldcard forgets a temporary seed
  phrase and a passphrase when it turns off.

* **Krux**

  Tap **Wallet**, then **Wallet Descriptor**, and load the file from the card.
  [Open the descriptor on the Amigo](https://docs.lianawallet.com/devices/krux/maix-amigo/#open-the-descriptor-on-the-amigo)
  and the steps after it show each screen.

  ![A Krux screen on a Maix Amigo titled Miniscript, listing keys A and B with fingerprint and path, key B in color at m/48h/0h/1h/2h, then the policy with older(52596) above the Load? question.](https://docs.lianawallet.com/images/guides/recovery/recover-with-bitcoin-core/krux-load-descriptor.webp)

  *The Krux colors the key it holds. In this example, it is key B, at the path I entered.*

  If the Krux shows `Invalid wallet:` with `xpub not a miniscript cosigner`, it
  does not hold your key. Go back to the previous step, and check the words, the
  passphrase and the derivation path.

  Sign before you turn the Krux off. The Krux forgets the seed phrase and the
  descriptor when it turns off.

## Sign on the signing device

### Save the PSBT to the SD card

Paste the value of `psbt`, without the quotes, into a plain text file named
`recovery.psbt`. Save the file to the top level of the SD card.

### Sign on the device

Insert the card into the Coldcard or the Krux, and sign the file as
[Sign air-gapped](https://docs.lianawallet.com/guides/air-gapped-signing/#sign-on-the-device) describes.
Check the address and the amount on the device's screen before you approve. The
device writes a signed copy next to the file, with `-signed` or `-part` in its
name.

* **Coldcard**

  The Coldcard names the copy `-part` even when it holds every signature the path
  needs. If the Coldcard also writes a `.txn` file, leave that file aside.

* **Krux**

  The Krux names the copy `-signed`.

If the path needs more signatures, sign that copy on the next device. A Coldcard
does not list a file with `-signed` in its name, so rename a Krux copy before
you give it to a Coldcard.

### Copy the signed PSBT

Put the card back into the computer. Open the signed copy in a text editor and
copy its text, without the line break at its end.

Then continue with [Broadcast the transaction](#broadcast-the-transaction).

## Sign with the seed phrase in Bitcoin Core

Sign with the seed phrase of a key only as a last resort, when you have no
signing device to restore it on. If you cannot run Liana, Bitcoin Core builds,
signs and broadcasts the transaction. If Liana runs, enter a seed phrase of 12
words with no passphrase in Liana instead, as
[Handle a missing piece](https://docs.lianawallet.com/guides/recovery/inherited-a-wallet/#handle-a-missing-piece)
describes. For any other seed phrase, Liana builds and broadcasts the
transaction, and Bitcoin Core only signs.

Bitcoin Core signs with the root key of your key's
[seed phrase](https://docs.lianawallet.com/learn/glossary/#seed-phrase), whatever its length. It reads no
words, so a BIP39 tool turns them into that key first.

Do not restore the seed phrase as a single-key wallet in other software. That
wallet does not know the script of the Liana wallet, where your coins sit, so
it cannot sign. Sparrow, for one, shows `No open wallets can sign.`

> [!CAUTION]
> **These steps put your key on this computer**
>
> The text editor, the history of your terminal and the Bitcoin Core wallet
> file all hold your private key. Malware on this computer can then spend every
> coin that this key can spend. If you can,
> [restore the seed phrase on a Coldcard or a Krux](#restore-the-seed-phrase-on-a-coldcard-or-a-krux)
> and sign with the device instead.

### Open a BIP39 tool offline

Disconnect the computer from the network, then open a BIP39 tool that works
without a connection.

### Enter the seed phrase

Enter the words in the tool. If your key has a passphrase, enter it too. Select
the Bitcoin network, or testnet on signet.

### Copy the root key

Copy the BIP32 root key and paste it into a text editor, without saving the
file. The key starts with `xprv`, or with `tprv` on signet. Close the tool,
then reconnect the computer to the network.

### Write the signing descriptor

1. Paste the wallet's descriptor into the text editor, without the `#` and the
   eight characters after it.
2. Find your key by the fingerprint in brackets at its start, such as
   `[c477fd13/48'/0'/0'/2']`. Replace the brackets and the xpub after them with
   the root key, followed by the path from the brackets. Keep what follows the
   xpub, such as `/<0;1>/*`.
3. If the fingerprint appears in more than one path, replace only its
   occurrence in the path you spend. In a `wsh(` descriptor, Bitcoin Core
   refuses two root keys written this way, with
   `contains duplicate public keys`.
4. Replace every `'` left in the descriptor with `h`.

*Your key in the descriptor*

```text
pkh([c477fd13/48'/0'/0'/2']xpub6E…/<0;1>/*)
```

*Your key in the signing descriptor*

```text
pkh(xprv9s21ZrQH…/48h/0h/0h/2h/<0;1>/*)
```

The other keys keep their xpub. With Bitcoin Core 25.0 to 28.x, split the
signing descriptor now, as steps 1 and 2 of the accordion in
[Import the descriptor](#import-the-descriptor) show. Give each copy its own
checksum in the step [Add the checksum](#add-the-checksum).

### Create the signing wallet

```bash
bitcoin-cli createwallet liana_signer false true
```

`false` keeps private keys enabled, and `true` creates the wallet blank, with
no key of its own. Bitcoin Core replies `"name": "liana_signer"`.

### Add the checksum

Replace `SIGNING_DESCRIPTOR` with the descriptor you wrote:

```bash
bitcoin-cli getdescriptorinfo "SIGNING_DESCRIPTOR"
```

*Reply, trimmed*

```json
{
  "checksum": "kq5dcyxj",
  "hasprivatekeys": true
}
```

Append `#` and the value of `checksum` to the descriptor. Ignore the checksum at
the end of `descriptor`, which belongs to the form without your private key.
`"hasprivatekeys": true` shows that Bitcoin Core read the root key.

### Import the signing descriptor

Replace `SIGNING_DESCRIPTOR` with the descriptor and its new checksum:

```bash
bitcoin-cli -rpcwallet=liana_signer importdescriptors "[{\"desc\": \"SIGNING_DESCRIPTOR\", \"timestamp\": \"now\", \"range\": [0, 10000]}]"
```

`"now"` skips the rescan, because this wallet only signs and needs no past
blocks.

*Reply*

```json
[
  {
    "success": true,
    "warnings": [
      "Not all private keys provided. Some wallet functionality may return unexpected errors",
      "Not all private keys provided. Some wallet functionality may return unexpected errors"
    ]
  }
]
```

Bitcoin Core warns because the descriptor holds no private key for the other
keys of the wallet. With two split copies, put two `{…}` entries in the list,
one per copy, each with the same `"timestamp"` and `"range"`.

### Sign the PSBT

* **PSBT from Bitcoin Core**

  Use this tab if you built the transaction in Bitcoin Core, in
  [Build the transaction](#build-the-transaction).

  Replace `PSBT` with the value of `psbt` from that section:

  ```bash
  bitcoin-cli -rpcwallet=liana_signer walletprocesspsbt "PSBT"
  ```

  *Reply, trimmed*

  ```json
  {
    "psbt": "cHNidP8BA…",
    "complete": true,
    "hex": "020000000001…"
  }
  ```

  `"complete": true` means the transaction carries every signature the path
  needs. Continue with [Broadcast the transaction](#broadcast-the-transaction),
  with this value of `psbt` as `SIGNED_PSBT`.

* **PSBT from Liana**

  Use this tab if Liana runs but cannot import the seed phrase of your key, and
  you have no signing device to restore it on. Liana imports only a seed phrase
  of 12 words with no passphrase, as
  [Restore the hot key on another computer](https://docs.lianawallet.com/devices/hot-key/#restore-the-hot-key-on-another-computer)
  shows.

  Liana builds and broadcasts the transaction, so you need no `liana_recovery`
  wallet.

  1. Export the recovery transaction to a file, as
     [Export the PSBT](https://docs.lianawallet.com/guides/air-gapped-signing/#export-the-psbt) shows. Open
     the file in a text editor and copy its text.
  2. Sign it without finalizing it, with `PSBT` replaced by that text:

     ```bash
     bitcoin-cli -rpcwallet=liana_signer walletprocesspsbt "PSBT" true "DEFAULT" true false
     ```

     The last `false` leaves the PSBT unfinalized. Liana imports no signature
     from a PSBT that Bitcoin Core finalized, as
     [Fix a failed import](https://docs.lianawallet.com/guides/air-gapped-signing/#fix-a-failed-import)
     explains. Bitcoin Core then replies `"complete": false`.
  3. Paste the value of `psbt`, without the quotes, into a plain text file named
     `recovery-signed.psbt`.
  4. Import that file into the draft, as
     [Import the signed PSBT](https://docs.lianawallet.com/guides/air-gapped-signing/#import-the-signed-psbt)
     shows. Then broadcast the transaction from Liana, as
     [Recover in Liana](https://docs.lianawallet.com/guides/recovery/spend-with-recovery-path/#broadcast-the-transaction)
     shows.

<details>
<summary>walletprocesspsbt says complete: false for a PSBT from Bitcoin Core?</summary>

Check that both descriptors give the same reply. Run this command with
the wallet's descriptor, then with the signing descriptor, each with its
checksum:

```bash
bitcoin-cli deriveaddresses "DESCRIPTOR" "[0,0]"
```

With Bitcoin Core 25.0 to 28.x, use the receive copy of each split descriptor.
If the two replies differ, the words or the passphrase you entered in the BIP39
tool are wrong. Correct them in the BIP39 tool, then repeat the steps from
[Copy the root key](#copy-the-root-key), with another name in place of
`liana_signer`. If the replies match, follow
`finalizepsbt says complete: false?` under
[Broadcast the transaction](#broadcast-the-transaction).

</details>

## Broadcast the transaction

### Finalize the PSBT

Replace `SIGNED_PSBT` with the content you copied:

```bash
bitcoin-cli finalizepsbt "SIGNED_PSBT"
```

*Reply*

```json
{
  "hex": "02000000000102ce70d6e08ca0b5e0…",
  "complete": true
}
```

`"complete": true` means the transaction carries every signature it needs.

### Test the transaction

Replace `HEX` with the value of `hex`:

```bash
bitcoin-cli testmempoolaccept "[\"HEX\"]"
```

*Reply, trimmed*

```json
[
  {
    "allowed": true,
    "vsize": 211,
    "fees": {
      "base": 0.00004220,
      "effective-feerate": 0.00020000
    }
  }
]
```

`"allowed": true` means Bitcoin Core would accept the transaction now.
`effective-feerate` is in BTC per 1,000 vbytes, so `0.00020000` means 20
sats/vbyte. If it is lower than you want, build and sign the transaction again
with a higher feerate.

### Broadcast

```bash
bitcoin-cli sendrawtransaction "HEX"
```

Bitcoin Core replies with the transaction ID and sends the transaction to the
network.

<details>
<summary>finalizepsbt says complete: false?</summary>

The PSBT lacks a signature. Sign it with the other keys the path needs. On the
recovery path, also check that every entry of `inputs` carries `sequence`, then
build the transaction again.

</details>
<details>
<summary>testmempoolaccept says non-BIP68-final?</summary>

A coin in the transaction has fewer confirmations than the path's timelock.
List the coins again with your timelock, such as `listunspent 52596`, and build
the transaction with those coins only.

</details>

## Next steps

- [Recover in Liana](https://docs.lianawallet.com/guides/recovery/spend-with-recovery-path/): Sign with any supported device, with fewer manual steps.
- [Find the descriptor](https://docs.lianawallet.com/guides/recovery/lost-descriptor/): Search every place where a copy of the descriptor can be.
