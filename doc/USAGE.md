# Start using Liana

> [!NOTE]
> This file is a copy of the [Liana documentation](https://docs.lianawallet.com/). Do not edit it: [`contrib/doc/README.md`](../contrib/doc/README.md) says how to update it. Its text is under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

## Install Liana

Download Liana for Linux, macOS, or Windows, and install it.

Source: https://docs.lianawallet.com/get-started/install/

### Download Liana

#### Open the download window

Go to [lianawallet.com/community](https://lianawallet.com/community/) and
select **Download Liana**.

[Video: Enter lianawallet.com/community in the address bar, then select Download Liana. The site shows one card per operating system.](https://docs.lianawallet.com/videos/get-started/open-download-window.mp4)

#### Select your operating system

Select the card for your computer.

* **Linux**

  The Linux card opens a second window, with one card per kind of distribution.
  Select **Debian-based** to save `liana-16.0-1_amd64.deb`, for Ubuntu and
  the distributions built on Debian. **Other distributions** saves an archive for
  any 64-bit Intel or AMD Linux. **Arch-based** opens the `liana-bin` package on
  the AUR.

* **macOS**

  Your browser saves `liana-16.0-macos.dmg`.

* **Windows**

  Your browser saves `liana-16.0.exe`.

> [!CAUTION]
> **Verify the file before you open it**
>
> A fake copy of Liana can steal your bitcoin. Follow
> [Verify your download](https://docs.lianawallet.com/get-started/verify-your-download/) first, then come
> back to install.

### Install the verified file

#### Linux

The Debian package needs Ubuntu 22.04, Debian 12, or a later version. On an
older system, [build Liana from source](https://docs.lianawallet.com/developers/build-from-source/).

##### Install the package

Open a terminal in the folder that holds the file, then run:

```bash
sudo dpkg -i liana-16.0-1_amd64.deb
```

With the **Other distributions** archive, extract it instead, and run
`liana-gui` from the extracted folder. It needs `libudev.so.1`, the udev
library, to talk to signing devices over USB.

With **Arch-based**, build and install the `liana-bin` package from the AUR
instead:

```bash
git clone https://aur.archlinux.org/liana-bin.git
cd liana-bin
makepkg -si
```

`makepkg` downloads the Debian package and checks it against the hash on the
`sha256sums` line of `PKGBUILD`. Before you run it, compare that hash with the
line of `liana-16.0-1_amd64.deb` in the hash list whose signature you
checked in
[Verify your download](https://docs.lianawallet.com/get-started/verify-your-download/#verify-the-signature-of-the-hash-list).
An AUR helper runs the same steps, with `paru`:

```bash
paru -S liana-bin
```

Or with `yay`:

```bash
yay -S liana-bin
```

Before the helper builds, check the `PKGBUILD` it downloads in the same way.

##### Open Liana

Select **Liana** in your application menu, or run this command in a terminal:

```bash
liana-gui
```

Liana opens on its **Welcome** screen.

#### macOS

##### Open the disk image

Open `liana-16.0-macos.dmg`. macOS opens a Finder window that holds
`Liana.app` and a shortcut to your **Applications** folder.

##### Move Liana to Applications

Drag `Liana.app` onto the **Applications** shortcut in that window.

##### Open Liana

Open `Liana.app` from your **Applications** folder. Liana opens on its **Welcome** screen.

#### Windows

##### Move the file to a permanent folder

Move `liana-16.0.exe` out of your downloads, for example to your desktop.
Liana for Windows has no installer and runs from that file.

##### Open Liana

Open `liana-16.0.exe`. Liana opens on its **Welcome** screen.

### Next steps

- [Create your first wallet](https://docs.lianawallet.com/get-started/first-wallet/): Select a template, add your keys, and set the timelock.

## Verify your download

Check that the file you downloaded is the file Wizardsardine published.

Source: https://docs.lianawallet.com/get-started/verify-your-download/

Run these commands before you open the file you downloaded.

### You will need

Put these three files in the same folder:

- The Liana file you downloaded in [Install Liana](https://docs.lianawallet.com/get-started/install/).
- `liana-16.0-shasums.txt`, the list of hashes.
- `liana-16.0-shasums.txt.asc`, the signature of that list.

Both text files are in the **Assets** list of the
[Liana 16.0 release on GitHub](https://github.com/wizardsardine/liana/releases/tag/v16.0).

You also need GnuPG. Run this command in a terminal:

```bash
gpg --version
```

If the terminal does not find the command, install GnuPG from
[gnupg.org](https://gnupg.org/download/). On Windows, the package is Gpg4win.

> [!CAUTION]
> **Do not open the file until every check passes**
>
> A modified copy of Liana can steal your bitcoin. If a check fails, delete the
> files and download them again.

### Check the hash and the signature

#### Open a terminal in the folder

Open a terminal, or PowerShell on Windows, and move to the folder that holds the
three files. In this example, they are in `~/Downloads`.

```bash
cd ~/Downloads
```

#### Check the hash of your file

* **Linux**

  ```bash
  sha256sum --check --ignore-missing liana-16.0-shasums.txt
  ```

  *Expected output*

  ```txt
  liana-16.0-1_amd64.deb: OK
  ```

  `FAILED` or `no file was verified` means the check did not pass.

  With the **Arch-based** package from the AUR, you have no file to check yet, so
  skip this step. Once you have verified the signature of the list, check that its
  hash for `liana-16.0-1_amd64.deb` matches the one in the
  `PKGBUILD`, as [Install Liana](https://docs.lianawallet.com/get-started/install/#install-the-verified-file)
  describes.

* **macOS**

  ```bash
  shasum -a 256 --check --ignore-missing liana-16.0-shasums.txt
  ```

  *Expected output*

  ```txt
  liana-16.0-macos.dmg: OK
  ```

  `FAILED` or `no file was verified` means the check did not pass.

* **Windows**

  ```powershell
  $hash = (Get-FileHash .\liana-16.0.exe -Algorithm SHA256).Hash.ToLower()
  Select-String -Path .\liana-16.0-shasums.txt -Pattern "$hash  liana-16.0.exe" -SimpleMatch
  ```

  PowerShell prints the line of the list that matches your file. `<line>` is its
  position in the list, and `<hash>` is the SHA-256 hash of your file:

  *Expected output*

  ```txt
  liana-16.0-shasums.txt:<line>:<hash>  liana-16.0.exe
  ```

  If PowerShell prints nothing, the hash does not match.

#### Import the signing key

Edouard Paris signs the Liana releases. Import his key from the
`keys.openpgp.org` keyserver.

```bash
gpg --keyserver hkps://keys.openpgp.org --recv-keys 5B63F3B97699C7EEF3B040B19B7F629A53E77B83
```

*Expected output*

```txt
gpg: key 9B7F629A53E77B83: public key "Edouard Paris (reine des reines) <m@edouard.paris>" imported
gpg: Total number processed: 1
gpg:               imported: 1
```

If GnuPG later reports that this key has expired, fetch its new expiry date
from the keyserver:

```bash
gpg --keyserver hkps://keys.openpgp.org --refresh-keys 5B63F3B97699C7EEF3B040B19B7F629A53E77B83
```

#### Verify the signature of the hash list

```bash
gpg --verify liana-16.0-shasums.txt.asc liana-16.0-shasums.txt
```

*End of the expected output*

```txt
gpg: Good signature from "Edouard Paris (reine des reines) <m@edouard.paris>" [unknown]
gpg: WARNING: This key is not certified with a trusted signature!
gpg:          There is no indication that the signature belongs to the owner.
Primary key fingerprint: 5B63 F3B9 7699 C7EE F3B0  40B1 9B7F 629A 53E7 7B83
     Subkey fingerprint: 4730 DDCC 64DF AEC1 6CEF  EB5B E65F 7A08 9C20 DC8F
```

Read three lines of that output:

- **Good signature:** Nobody altered the hash list after Edouard Paris signed
  it. `BAD signature` means someone altered the list. Delete the files.
- **WARNING:** GnuPG prints it for every key you have not marked as trusted. It
  is not a failure.
- **Primary key fingerprint:** Compare it with the fingerprint on the
  [security page of lianawallet.com](https://lianawallet.com/security/) and in
  the repository's
  [`SECURITY.md`](https://github.com/wizardsardine/liana/blob/master/SECURITY.md).
  The 40 characters must be identical.

### Next steps

- [Install Liana](https://docs.lianawallet.com/get-started/install/#install-the-verified-file): Install the file you verified, then open Liana.

## Reproducible builds

Why anyone can check that a Liana binary was built from the published source.

Source: https://docs.lianawallet.com/learn/reproducible-builds/

Reviewers read Liana's source code. You run something else: an executable of tens of
megabytes, such as `liana-16.0.exe`, which a compiler made from that source and
nobody reads.

### Reviewing the source does not cover the binary

Between the source and your file sits a build: a machine, a compiler, libraries,
and the person who runs them. If one of them is compromised, the binary can
carry code that appears in no source file.

This has happened. Malware called XcodeGhost spread through modified
installers of Xcode, Apple's developer tools. Developers who used them shipped
iOS apps with malicious code they never wrote.
[reproducible-builds.org](https://reproducible-builds.org/) draws the lesson:
"Recompiling these applications with a clean compiler would have made
the problem easily visible."

A tampered Liana binary puts you in the case of
[a compromised computer](https://docs.lianawallet.com/learn/threat-model/#the-computer-running-liana-is-compromised).
It can show you a receive address that is not yours.

### A signature proves who published the file, not how it was built

[Verify your download](https://docs.lianawallet.com/get-started/verify-your-download/) shows that your file
is the one Wizardsardine published. The hash proves nobody altered your copy.
The PGP signature proves Edouard Paris's key signed the list of hashes.

If the release machine was compromised, or a maintainer turned malicious, that
signed list carries the hash of a poisoned file. Your check still prints
`Good signature`. You need both checks: the signature for who published the
file, a reproducible build for what it contains.

![Four files on two axes: whether a hash and PGP signature prove who published the file, and whether a reproducible build ties its bytes to the public source.](https://docs.lianawallet.com/images/learn/reproducible-builds/what-a-signature-proves.webp)

*A file from a compromised release machine still carries a good signature. Only a reproducible build ties the file to the source.*

### A reproducible build lets anyone compare the bytes

reproducible-builds.org gives the definition: "A build is reproducible if given
the same source code, build environment and build instructions, any party can
recreate bit-by-bit identical copies of all specified artifacts."

You no longer have to trust the release machine. Several people build the same
release tag on their own computers and hash the results. If every hash
matches, the binary comes from the public source. If one differs, do not trust
the file until someone explains why.

![Four independent builders build one public source tree at release tag v16.0 on their own machines. Their SHA-256 hashes of liana-16.0-noncodesigned.exe converge on one matching hash.](https://docs.lianawallet.com/images/learn/reproducible-builds/independent-builders-compare.webp)

*Matching hashes from independent machines prove the binary comes from the public source.*

An ordinary build leaves traces of when and where it ran. As
reproducible-builds.org puts it, "Timestamps make the biggest source of
reproducibility issues." The GNU linker writes the time of linking into a
Windows `.exe` unless told not to. Liana's Windows build tells it not to, with
`--no-insert-timestamp`. Liana's release script also dates the files in its
`.tar.gz` archives and in its macOS `.dmg` to the release commit, and sorts the
files of each `.tar.gz` by name.

> [!NOTE]
> **A reproducible build does not prove the source is honest**
>
> A backdoor written into the source comes out of every build, byte for byte.
> Public review of the source covers that risk.

### Guix and Nix give every builder the same environment

The same source gives the same bytes only with the same compiler, libraries and
options. Guix and Nix are functional package managers. Guix names each package
directory after a hash of every input used to build it. Nix builds in isolation:
"a build process will only find resources that have been declared explicitly as
dependencies."

Liana's Linux build runs `guix time-machine` on one fixed Guix commit, so a
builder gets the same compiler years later. The Nix build pins every input in
`flake.lock`. The Guix container has no network access. The build script
downloads the Rust libraries listed in `Cargo.lock` before the container starts.

### Someone still compiles the compiler

Pinning the compiler leaves one question: who built that compiler? As
[bootstrappable.org](https://bootstrappable.org/) puts it, "Compilers are often
written in the language they
are compiling." Rust is one of them. Nobody can audit an opaque binary, so
bootstrappable builds shrink the binaries at the start of that chain.

Guix announced its Full-Source Bootstrap in April 2023, for x86_64 and i686
Linux:

- A 256-byte program, `hex0`, turns hexadecimal text into bytes. Its source is
  commented hexadecimal, so a person can check it byte by byte. It was 357
  bytes at the announcement. A second seed of 640 bytes, `kaem-optional`, runs
  the build commands.
- `hex0` builds the `stage0-posix` tools, each a little more capable, up to
  M2-Planet, a compiler for "a subset of the C language".
- M2-Planet builds GNU Mes, a Scheme interpreter that comes with a C compiler.
- Mes builds a patched TinyCC. That TinyCC builds a newer one, which builds
  GCC 2.95.3.
- That old GCC builds newer ones up to the modern toolchain, then "a package
  graph of more than 22,000 nodes".

Guix builds Rust the same way, starting from mrustc, a Rust compiler written in
C++.

![A staircase of builds rising from hex0, the 256-byte seed drawn as a leaf, through stage0-posix, M2-Planet, GNU Mes, two TinyCC builds, GCC 2.95.3 and the modern toolchain to more than 22,000 packages, all resting on a precompiled 12 MiB GNU Guile.](https://docs.lianawallet.com/images/learn/reproducible-builds/bootstrap-ladder.webp)

*Each step builds the next one, from a seed a person can read, on top of a precompiled Guile.*

Some binaries stay outside the chain: the 12 MiB Guile that drives these first
builds, four static tools that unpack it, 92 MiB of static tools that patch
sources, and the kernel of the build machine.
Guix can also download the tools pre-built from its build farm, which you then
trust. You can refuse them and build the whole chain yourself.
[Bootstrap a release](https://docs.lianawallet.com/developers/bootstrappable-builds/) takes you there one
stage at a time.

### Bitcoin Core set the precedent

The Guix announcement names the Bitcoin community as one of the first to put
bootstrappable builds into practice. Since version 22.0, Bitcoin Core builds its
releases with Guix. Independent contributors publish their PGP-signed hash lists
in the public `guix.sigs` repository. Bitcoin Core publishes a release only
after six or more of them get matching results. Carl Dong's talk
[Bitcoin Build System Security](https://www.youtube.com/watch?v=I2iShmUTEl8),
from Breaking Bitcoin 2019, is a short introduction to these builds.

### How Liana builds each platform

One Linux machine builds every Liana release with `contrib/release/release.sh`:

| Platform | Release files | Built with | Bootstrappable |
| --- | --- | --- | --- |
| Linux, x86_64 | `liana-16.0-x86_64-linux-gnu.tar.gz`, `liana-16.0-1_amd64.deb` | Guix | Yes |
| macOS, Intel and Apple silicon | `liana-16.0-x86_64-apple-darwin.tar.gz`, `liana-16.0-aarch64-apple-darwin.tar.gz`, `liana-16.0-macos-noncodesigned.dmg` | Nix | C compilers only |
| Windows | `liana-16.0-noncodesigned.exe` | Nix | C compilers only |

The Linux build compiles with Guix's own Rust, so its chain goes down to the
256-byte seed. Nix cross-compiles macOS and Windows with the official Rust
1.88.0 binary, pinned by hash. macOS also needs Apple's `Xcode_12.2.xip`, which
each builder downloads from Apple. The build compiles neither from source: Nix
only edits the Rust binary so that it loads its libraries from the Nix store.
[Bootstrap a release](https://docs.lianawallet.com/developers/bootstrappable-builds/#review-what-the-build-still-trusts)
lists the other binaries that these builds take.

![contrib/release/release.sh builds the Linux files with Guix, bootstrappable down to a 256-byte seed, and the macOS and Windows files with Nix, from Rust 1.88.0 and Xcode\_12.2.xip taken as is. Code signing then turns two noncodesigned twins into files only the key holder can produce.](https://docs.lianawallet.com/images/learn/reproducible-builds/liana-release-build-paths.webp)

Two code-signed release files are not in the table. `liana-16.0-macos.dmg`
carries a macOS code signature from Edouard Paris's Apple Developer ID.
`liana-16.0.exe` carries a Windows code signature from Wizardsardine, LDA. Only
the holder of the signing keys can produce these bytes. You rebuild their
noncodesigned twins instead. `liana-16.0.exe` is
`liana-16.0-noncodesigned.exe` with a few header bytes changed and
a signature appended. In Liana 16.0, signing changed seven bytes and appended
10,560 bytes.

### Signed commits tie the source to its authors

A reproducible build says nothing about who wrote the source. Maintainers sign
nearly every merge commit that brings changes into `master`. Wizardsardine's
`maintainer-tools` repository lists the two keys it trusts for them. Edouard
Paris signs the release tag, then the hash list.

Liana has no equivalent of `guix.sigs`. When you reproduce a Liana release, you
are the independent builder.
[Reproduce a release](https://docs.lianawallet.com/developers/reproducible-builds/) walks you through the
builds and the checks.

### Next steps

- [Threat model](https://docs.lianawallet.com/learn/threat-model/): The losses Liana covers, and the ones it does not.
- [Liana in brief](https://docs.lianawallet.com/learn/how-liana-works/): What Liana is, and what runs where.

## Run lianad

Start the Liana daemon without a window on Bitcoin Core or an Electrum server, check that it answers, and open its wallet in Liana.

Source: https://docs.lianawallet.com/developers/run-lianad/

### You will need

- **Linux or macOS:** The Linux and macOS release archives contain `lianad` and
  `liana-cli`. You can also
  [build them from source](https://docs.lianawallet.com/developers/build-from-source/). On Windows,
  `lianad` serves no JSON-RPC API and `liana-cli` does not exist. The `lianad`
  that `liana-gui` runs inside itself serves none either, so start `lianad` on
  its own, as this page shows.
- **The descriptor:** The wallet's descriptor on one line, checksum included,
  for the configuration file. Copy it from **Settings** > **Wallet** in Liana,
  or from the `daemon.toml` that Liana wrote for the wallet. Wizardsardine does
  not recommend keeping this plain-text descriptor as a backup, for privacy.
  Whoever reads it sees your balance, your history and your timelocks, as
  [The descriptor is private, not secret](https://docs.lianawallet.com/learn/descriptors/#the-descriptor-is-private-not-secret)
  explains.
- **A backend:** [Bitcoin Core](https://bitcoincore.org/en/download/) 24.0.1
  or later (26.0 or later for a Taproot descriptor, 28.0 or later on
  `testnet4`), or an Electrum server. Run Bitcoin Core on the same machine and
  under the same user as `lianad`, as
  [Connect Bitcoin Core](https://docs.lianawallet.com/developers/configuration/#connect-bitcoin-core)
  explains. A pruned Bitcoin Core works, with
  [limits on rescans](https://docs.lianawallet.com/learn/backends/#what-pruning-costs-you).

### Start lianad on your descriptor

#### Write the configuration file

Save the file for your backend as `lianad.toml`. Write absolute paths, because
`lianad` does not expand `~`.

* **Bitcoin Core**

  *lianad.toml*

  ```toml
  data_directory = "/home/user/.lianad"
  main_descriptor = "<your descriptor>"

  [bitcoin_config]
  network = "bitcoin"

  [bitcoind_config]
  addr = "127.0.0.1:8332"
  cookie_path = "/home/user/.bitcoin/.cookie"
  ```

  Set `addr` to the IP address and RPC port of Bitcoin Core, port `8332` on
  mainnet. Write an IP address, because `lianad` rejects a hostname such as
  `localhost`. Set `cookie_path` to the `.cookie` file in Bitcoin Core's data
  directory.

* **Electrum server**

  *lianad.toml*

  ```toml
  data_directory = "/home/user/.lianad"
  main_descriptor = "<your descriptor>"

  [bitcoin_config]
  network = "bitcoin"

  [electrum_config]
  addr = "ssl://electrum.example.com:50002"
  ```

  Keep the `ssl://` prefix for a TLS connection. Without a prefix, `lianad`
  connects over plain TCP.

Set `network` to the network of your wallet: `bitcoin` for mainnet, or
`testnet`, `testnet4`, `signet` or `regtest`. The descriptor's keys (`xpub` on
mainnet, `tpub` elsewhere) and the backend must be on that network, or
`lianad` refuses to start.

Set `data_directory`. Without it, `lianad` uses the folder Liana keeps for its
own mainnet wallets, `~/.liana/bitcoin` on Linux or
`~/Library/Application Support/Liana/bitcoin` on macOS. For every other key,
see [Configure lianad](https://docs.lianawallet.com/developers/configuration/).

#### Start lianad

Check that your backend is running, because `lianad` does not start without
it. Then start `lianad`:

```bash
lianad --conf /home/user/lianad.toml
```

`lianad` stays in the foreground and logs to standard output. It is ready when
it logs `JSONRPC server started.` Run it under your service manager to keep it
up. `lianad` needs its backend for as long as it runs, so keep the backend
running too.

Always pass `--conf`. Without it, `lianad` reads `~/.liana/liana.toml` on Linux
or `~/Library/Application Support/Liana/liana.toml` on macOS.

#### Check that lianad answers

Run `getinfo` with the same file, as the user who started `lianad`, since
`lianad` restricts its socket to that user:

```bash
liana-cli --conf /home/user/lianad.toml getinfo
```

*Output, trimmed*

```json
{
  "result": {
    "block_height": 967000,
    "network": "bitcoin",
    "rescan_progress": null,
    "sync": 1.0,
    "version": "16.0"
  }
}
```

Check two fields, and see [`getinfo`](https://docs.lianawallet.com/developers/json-rpc-api/#getinfo) for
the others:

- **`network`:** The network of your file.
- **`sync`:** Reaches `1.0` once Bitcoin Core has validated the whole chain,
  and stays lower while it syncs. With an Electrum server, it is always `1.0`.

If `liana-cli` prints `Could not connect to`, follow
[Fix a connection failure](https://docs.lianawallet.com/developers/liana-cli/#fix-a-connection-failure).

### Rescan an existing wallet on Bitcoin Core

With Bitcoin Core, `lianad` only sees transactions from about the block
Bitcoin Core had reached when `lianad` first started. Coins the wallet
received earlier do not show until you rescan from a date before its first
transaction:

```bash
liana-cli --conf /home/user/lianad.toml startrescan 1704067200
```

The parameter is a UNIX timestamp, here 1 January 2024 at 00:00 UTC. Follow
the progress in the `rescan_progress` field of `getinfo`.

### Stop lianad

```bash
liana-cli --conf /home/user/lianad.toml stop
```

### Attach Liana to a running lianad

When Liana opens a wallet, it first looks for `lianad_rpc` in the wallet's
folder. If a `lianad` answers there, Liana uses it instead of starting its own.
Run `lianad` on the `daemon.toml` that Liana wrote for that wallet. Liana then
does not start the Bitcoin Core it manages for you, so use this only for a
wallet on your own Bitcoin Core or on an Electrum server.

![Liana and liana-cli both connect to lianad through the same lianad\_rpc socket, in the wallet's folder next to daemon.toml. Only lianad talks to your own Bitcoin Core or an Electrum server. Inside Liana, its own lianad and Bitcoin Core are drawn dashed, not started.](https://docs.lianawallet.com/images/developers/run-lianad/lianad-socket-and-backend.webp)

*Liana and liana-cli reach the same lianad through one socket in the wallet's folder. Only lianad talks to the backend.*

#### Find the wallet's daemon.toml

* **Linux**

  ```bash
  find ~/.liana -name daemon.toml
  ```

* **macOS**

  ```bash
  find ~/Library/Application\ Support/Liana -name daemon.toml
  ```

If `find` prints several files, take the one whose folder starts with your
descriptor's checksum, the eight characters after `#` (see
[Find the files of a wallet](https://docs.lianawallet.com/guides/multiple-wallets/#find-the-files-of-a-wallet)).
A wallet created before Liana 11.0 keeps its `daemon.toml` directly in the
network folder, such as `~/.liana/bitcoin/`.

#### Quit Liana

Liana looks for the socket only when it opens a wallet.

#### Start lianad on that file

Pass the path that `find` printed:

* **Linux**

  ```bash
  lianad --conf ~/.liana/bitcoin/data/<checksum>-<timestamp>/daemon.toml
  ```

* **macOS**

  The path holds a space, so put it in quotes:

  ```bash
  lianad --conf "$HOME/Library/Application Support/Liana/bitcoin/data/<checksum>-<timestamp>/daemon.toml"
  ```

#### Open the wallet in Liana

Start Liana and open the wallet. If you keep Liana's files outside the default
folder, start it with this command, where `<path>` is that folder:

```bash
liana-gui --datadir <path>
```

Liana treats a `lianad` it did not start differently:

- It does not let you edit the backend. Edit `daemon.toml`, then restart
  `lianad`.
- Quitting Liana leaves `lianad` running.

### Next steps

- [Configure lianad](https://docs.lianawallet.com/developers/configuration/): Every key, with its default.
- [Use liana-cli](https://docs.lianawallet.com/developers/liana-cli/): Drive `lianad` from a shell.

## Store the descriptor

Pick the private places that hold your encrypted descriptor backup.

Source: https://docs.lianawallet.com/guides/descriptor-backup/

### You will need

- **The encrypted descriptor backup:** The `liana.bip138` file, which holds
  your wallet's [descriptor](https://docs.lianawallet.com/learn/glossary/#descriptor). To save it again, go
  to **Settings** > **Wallet** and select **Back up encrypted descriptor**.
- **A key of the wallet:** One of its signing devices, or the xpub of one of
  its keys, to check that a copy opens.

### Keep the file in private places

Back up the descriptor only as the encrypted `liana.bip138` file.
Wizardsardine does not recommend keeping the plain-text descriptor as a backup,
for privacy. Keep the file in as many private places as you like, so that you
never lose the last copy. Whoever can open a place learns that you own a
Bitcoin wallet, so choose places where that is fine with you, as
[A copy tells its reader that you own a Bitcoin wallet](https://docs.lianawallet.com/learn/descriptors/#a-copy-tells-its-reader-that-you-own-a-bitcoin-wallet)
explains.

![Copies of the encrypted descriptor backup liana.bip138 sit today in cloud storage, in an email to yourself, in a password manager, on a USB drive, with your heir, with a relative you trust and with a notary or lawyer, plus an optional paper copy. By recovery day the email account has closed, the USB drive has failed and the paper has worn out, but the other copies remain, so you still have the descriptor.](https://docs.lianawallet.com/images/guides/descriptor-backup/copies-in-private-places.webp)

*Each private place adds a copy. If some places fail, the copies left in the others still hold your descriptor.*

Keep the `liana.bip138` file in digital places like these:

- In your cloud storage, such as Google Drive, iCloud Drive, Dropbox,
  OneDrive, or Proton Drive, in a folder you share only with people you choose.
- In an email to yourself, with the file attached.
- In a password manager that stores files, such as KeePassXC or Bitwarden.
- In a note to yourself in a messaging app, such as Note to Self in Signal.
- On a USB drive, a microSD card, an external disk, or another computer of
  yours.
- On a home server or a NAS that you run.

Keep a copy on a USB drive or a microSD card in places like these too:

- With your heir, in a sealed tamper-evident envelope.
- With a relative you trust, in the same kind of envelope.
- With your notary or lawyer, alongside your will.
- With your own seed phrase backups.
- In a safe deposit box, if you already keep one.

Seal the envelopes rather than opening them to check. A tamper-evident seal
shows at a glance whether someone opened one.

You can add a paper copy of the encrypted descriptor backup to the copies
above. But paper wears out over time. The same redundancy is also harder to
get with paper than with digital copies. So Wizardsardine recommends never
keeping only paper copies of the encrypted descriptor backup, unlike a seed
phrase, which you keep on paper or metal.

> [!CAUTION]
> **Redundancy comes first**
>
> The biggest risk is having no copy left on the day you need one to recover
> the wallet, not a leaked copy. Do not hesitate to make many copies of the
> encrypted descriptor backup. The places above add up, so use several of them
> instead of choosing one.

### Keep the file out of public places

Do not publish the file on purpose, least of all where it can be tied to your
name, such as a social network. If you share a cloud copy, share it with the
people you choose, never with anyone who has the link. If a copy ends up where
you did not mean it to, follow
[A leaked copy is not an emergency](https://docs.lianawallet.com/learn/descriptors/#a-leaked-copy-is-not-an-emergency).

### Check that a copy opens

A copy that Liana cannot open does not restore the wallet. Check a copy each
time you save a new encrypted descriptor backup.

#### Open the copy in Liana

If the wallet is open, select the plus icon at the end of the tab bar to reach
the launcher. If the launcher shows another network, select the network of the
wallet in the list at the top right. Then follow
[Decrypt an encrypted backup](https://docs.lianawallet.com/guides/recovery/lost-descriptor/#decrypt-an-encrypted-backup)
with the copy. On **Choose backend**, click **Select** under
**Use your own node**, even for a wallet on Liana Connect. Liana then stays on
**Import the wallet** once the file opens.

#### Check that Liana imported the file

Liana shows `Backup successfully imported!` on **Import the wallet**. If Liana
cannot open the copy with any key of the wallet, replace it with a new one,
saved as [You will need](#you-will-need-2) describes.

![Liana's Import the wallet screen with a check mark on Import a backup and the line Backup successfully imported!, below Previous at the top left.](https://docs.lianawallet.com/images/guides/change-backend/import-the-wallet.webp)

*The check mark and Backup successfully imported! show that Liana opened the copy.*

#### Leave without adding the wallet

Select **Previous** until you are back on the launcher. Liana adds a wallet
only at the last step of the setup.

### Next steps

- [Set up inheritance](https://docs.lianawallet.com/guides/inheritance/): Prepare what your heir needs to use the recovery path.
- [Find the descriptor](https://docs.lianawallet.com/guides/recovery/lost-descriptor/): Look for a copy of a descriptor you lost.

## Refresh coins

Send coins back to your own wallet so that their timelock starts over.

Source: https://docs.lianawallet.com/guides/refresh-coins/

> [!CAUTION]
> **Liana warns you but never refreshes on its own**
>
> Once a coin's timelock has run out, its
> [recovery path](https://docs.lianawallet.com/learn/spending-paths/#a-recovery-path-adds-a-wait-to-a-set-of-keys)
> opens. Enough keys of that path to meet its threshold, for example 1 of 3,
> can then move the coin without you. Liana shows the warning, but you have to
> sign and broadcast the refresh.

### Find the coins to refresh

Liana counts down to the first recovery path, the one with the shortest
timelock. It warns you once a confirmed coin has 10% or less of that timelock
left.

- **Dashboard:** A card shows the time left for the coin closest to its
  timelock, such as
  `≈ 3 months, 2 days left before first recovery path becomes available.`
  From the 10% mark, a warning replaces it, such as
  `Recovery path is or will soon be available for 2 coin(s).`, with a
  **Reset timelock** button.
- **Coins/UTXOs:** Each coin carries a pill with the time left, such as
  `~1 month, 6 days`. The pill reads `~2 days`, then `Today`, then `Available`
  once the recovery path can spend the coin. Liana lists the oldest coins
  first, so the coins with the least time left sit at the top.

![The Dashboard of Long-term savings with a balance of 2.45 BTC, the warning Recovery path is or will soon be available for 4 coin(s) next to a Reset timelock button, and the start of Payment history.](https://docs.lianawallet.com/images/guides/refresh-coins/dashboard-expiry-warning.webp)

*Once a coin has 10% of its timelock left, the Dashboard shows this warning and a Reset timelock button.*

### Decide which coins to refresh together

Liana sends every coin you tick back to your wallet in one transaction. The
coins you leave unticked keep their own countdown.

- **One coin per refresh:** The transaction links that coin to its successor
  and to nothing else. Each refresh pays its own fee.
- **Several coins in one refresh:** One transaction and one fee cover them all.

> [!WARNING]
> **Merging coins links them for good**
>
> A refresh of several coins shows on-chain, permanently, that they share an
> owner. If you would rather not link coins from different sources, refresh
> them separately. See [Privacy](https://docs.lianawallet.com/learn/privacy/#a-refresh-links-the-coins-it-merges).

To refresh a coin worth less than its refresh fee plus 500 sats, tick it
together with a larger coin. Liana creates no coin worth less than 500 sats.

### Refresh the expiring coins

#### Select Reset timelock

On the **Dashboard**, select **Reset timelock**. Liana opens the
**Self-transfer** screen with every expiring coin ticked.

#### Check the ticked coins

Under **Coins selection**, Liana lists the ticked coins first. Tick a coin to
add it, or untick it to refresh it later.

#### Set the feerate

Enter a [feerate](https://docs.lianawallet.com/learn/glossary/#feerate) in **Feerate:**, as for a payment.
See [Send bitcoin](https://docs.lianawallet.com/guides/send/). Liana shows the fee of the refresh next to
it. A refresh started weeks before the deadline can use a low feerate and wait
longer for a block.

#### Label the new coin

With several coins ticked, enter a label in **Transaction label**, for example
`Refresh 2026`. Liana gives it to the refresh and to the new coin.

![The Self-transfer screen of Long-term savings with Refresh 2026 in Transaction label, a feerate of 2 with a fee of 568 sats, and four coins ticked under Coins selection, from Exchange withdrawal at about 10 days to Coins from the old wallet at about 1 month.](https://docs.lianawallet.com/images/guides/refresh-coins/self-transfer-ticked.webp)

*With several coins ticked, the Transaction label you enter names the refresh and the new coin.*

With a single coin ticked, skip this step. The new coin shows the label of the
coin it spends, as a [default label](https://docs.lianawallet.com/guides/labels/#read-a-default-label).

#### Select Next

Select **Next**. Liana builds the refresh and shows `Self-transfer` in place of
an amount, above the **Miner fee:**.

[Video: Select Reset timelock, enter a feerate, then select Next. Liana ticks the expiring coins and shows the refresh as a Self-transfer with its miner fee.](https://docs.lianawallet.com/videos/guides/refresh-coins/reset-timelock.mp4)

#### Sign with the primary spending path

Select **Sign**, then sign with a key of the primary spending path, as in
[Send bitcoin](https://docs.lianawallet.com/guides/send/#sign-the-transaction).

![The unsigned draft Refresh 2026, a Self-transfer with a miner fee of 568 sats at about 2 sats/vbyte, the Signatures 0 of 1 card that requires 1 more signature from My Ledger with its Sign button, and the rows 4 coins spent and Change.](https://docs.lianawallet.com/images/guides/refresh-coins/refresh-draft-unsigned.webp)

*The refresh is a Self-transfer: no amount leaves the wallet. Sign it as you would a payment.*

#### Broadcast the refresh

Select **Broadcast**, then select **Broadcast** again in the
**Broadcast the transaction** window. Liana shows `Transaction is broadcast`.

#### Wait for a block to confirm it

Liana drops the **Dashboard** warning as soon as you broadcast. The timelock of
the new coin starts only at the block that confirms the refresh. Until then,
the old coins keep their countdown on-chain.

In **Coins/UTXOs**, the new coin reads `Unconfirmed`, then shows close to the
full timelock, such as `~11 months, 30 days`. If it stays unconfirmed, select
the refresh in **Transactions**, then select **Bump fee**, as in
[Send bitcoin](https://docs.lianawallet.com/guides/send/#speed-up-or-cancel-an-unconfirmed-transaction).

### Refresh a single coin

#### Expand the coin

Select **Coins/UTXOs**, then select the coin. Liana shows
`First recovery path will be available in … blocks`, or
`Recovery path is active` once the timelock has run out.

#### Select Reset timelock on the coin

Select **Reset timelock**. Liana opens the **Self-transfer** screen with this
coin ticked. Continue from the feerate step above.

[Video: Select a coin to expand it, then select Reset timelock. Liana opens Self-transfer with only that coin ticked.](https://docs.lianawallet.com/videos/guides/refresh-coins/refresh-one-coin.mp4)

You can also start from the **Send** screen. Select **Self-transfer** next to
its title, then tick the coins yourself.

### Next steps

- [Use coin control](https://docs.lianawallet.com/guides/coin-control/): Pick by hand the coins a payment spends.
- [Recover in Liana](https://docs.lianawallet.com/guides/recovery/spend-with-recovery-path/): Spend a coin whose timelock has run out.

## Recover in Liana

Sign with a recovery key and send the coins whose timelock has expired to a wallet you control.

Source: https://docs.lianawallet.com/guides/recovery/spend-with-recovery-path/

### You will need

- **The wallet, open in Liana:** On a computer that does not have it yet, add
  it from its descriptor first, as
  [Claim an inheritance](https://docs.lianawallet.com/guides/recovery/inherited-a-wallet/) shows.
- **A key of the recovery path:** The signing device that holds it, with its
  PIN. The page of your device in [Signing devices](https://docs.lianawallet.com/devices/) covers its
  setup. With only the seed phrase of a signing device, see
  [Handle a missing piece](https://docs.lianawallet.com/guides/recovery/inherited-a-wallet/#handle-a-missing-piece).
- **A destination address:** An address of another wallet you control, checked
  on that wallet's signing device.

### Build the recovery transaction

#### Open Recovery

Select **Recovery** in the sidebar. Liana lists each recovery path that can
spend at least one coin now. For each one, it shows the signatures the path
needs, the keys that can give them, and how many coins it can recover, with
their total.

![Liana's Recovery page listing one available recovery path, 1 signature from Heir key, which can recover 3 coins totalling 1.45 BTC, with an unticked checkbox and an inactive Next button.](https://docs.lianawallet.com/images/guides/recovery/spend-with-recovery-path/recovery-path-available.webp)

*Recovery lists each path that can spend now. Tick the one that lists your key.*

If Liana shows `No recovery path is currently available.`, no coin has reached
the end of its timelock yet. See
[Check when your key can spend](https://docs.lianawallet.com/guides/recovery/inherited-a-wallet/#check-when-your-key-can-spend).

#### Tick your recovery path

Tick the path that lists your key, then select **Next**. Liana shows a key by
its alias, or by its fingerprint when it has none. If you hold the keys of
several paths, tick the one that can recover the most coins.

[Video: Tick the recovery path that lists your key, then select Next. Liana ticks every coin that the path can spend.](https://docs.lianawallet.com/videos/guides/recovery/spend-with-recovery-path/tick-recovery-path.mp4)

#### Enter the destination address

Paste the address into **Address**.

> [!CAUTION]
> **Check the address before you continue**
>
> Liana sends every coin of the transaction to this one address. A mistyped
> address, or one that malware swapped on your computer, loses all of them.
> Check that it matches the address on the receiving wallet's signing device.

#### Describe the transaction

Enter a label in **Payment label**, for example `Recovery to new wallet`.

#### Set the feerate

Enter a [feerate](https://docs.lianawallet.com/learn/glossary/#feerate) in **Feerate:**, in sats/vbyte.
Look up the current rates on a mempool explorer, for example
[mempool.space](https://mempool.space/) or your own self-hosted instance.

Liana then shows the fee and fills in **Amount (BTC)** with the total of the
coins minus the fee.

> [!TIP]
> **Using Liana Connect?**
>
> With **Fiat price:** turned on in **Settings** > **General**, Liana selects
> **Smart select**. It replaces the field with the **Low** and **High**
> presets, plus **Medium** when Liana Connect provides one. Select **Manual** to
> enter your own feerate.

[Video: Enter the destination address, a description, and a feerate. Liana fills in the amount, which is the total of the coins minus the fee.](https://docs.lianawallet.com/videos/guides/recovery/spend-with-recovery-path/fill-recovery-form.mp4)

#### Review the coins

Under **Coins selection**, Liana lists and ticks every coin that this path can
spend now. To leave a coin in the wallet, untick it. The same path can spend it
later.

#### Select Next

Select **Next** to build the transaction. If it stays inactive, fix what the
message under it names.

![The bottom of the Recovery form with an address, the payment label Recovery to new wallet, an empty Amount (BTC), an empty Feerate field, three ticked coins under Coins selection, and an inactive Next button above the line A recipient amount is missing or invalid.](https://docs.lianawallet.com/images/guides/recovery/spend-with-recovery-path/next-inactive.webp)

*With no feerate, Liana cannot fill in the amount, so Next stays inactive and the line under it says what is missing.*

<details>
<summary>Next stays inactive?</summary>

| Message | Fix |
| --- | --- |
| `A recipient address is missing or invalid` | Paste the address again. Check that it is for this network. |
| `Payment description is missing or invalid` | Enter a **Payment label**. Keep it to 80 bytes. |
| `A recipient amount is missing or invalid` | Enter a feerate in **Feerate:**, and tick at least one coin under **Coins selection**. Liana then fills in the amount. |

</details>

### Sign and broadcast the transaction

#### Check the transaction

Read the amount and the **Miner fee:** at the top of the draft. Select
**1 payment** to show the destination address, and check that it matches the
one you entered.

![The unsigned recovery draft of 1.44997290 BTC with a miner fee of 2,710 sats at about 10 sats/vbyte, the Signatures 0 of 1 card that requires 1 more signature from Heir key, 3 coins spent, and the 1 payment row open on the label Recovery to new wallet and its address.](https://docs.lianawallet.com/images/guides/recovery/spend-with-recovery-path/draft-before-signing.webp)

*Read the miner fee, then check that the address under 1 payment matches the one you entered.*

#### Sign with the recovery key

Connect and unlock the signing device, then select **Sign**. Liana opens the
**Select signing device to sign with:** window. Select the device. Check the
address and the amount on its screen, then confirm on the device. If Liana does
not let you select the device, see the accordion under these steps.

To sign with the wallet's hot signer
([not recommended for a wallet that holds real bitcoin](https://docs.lianawallet.com/devices/hot-key/#before-you-start))
instead, select it in the same list, then select outside the window to close
it.

#### Add the other signatures

If the **Signatures** count is below its threshold, such as `1 of 2`, select
**Sign** again with each of the other keys. To sign away from this computer,
follow [Sign air-gapped](https://docs.lianawallet.com/guides/air-gapped-signing/).

#### Broadcast the transaction

When the **Signatures** count reaches its threshold, select **Broadcast**, then
select **Broadcast** in the **Broadcast the transaction** window. Liana shows
`Transaction is broadcast`.

[Video: In this example, I select the recovery key, Heir key, in the signing window and confirm on the Specter DIY. Once the draft turns to To broadcast, I select Broadcast twice. Liana shows Transaction is broadcast.](https://docs.lianawallet.com/videos/guides/recovery/spend-with-recovery-path/sign-and-broadcast.mp4)

<details>
<summary>Liana does not let you select your device?</summary>

- `This signing device is not part of this spending path.`: The device holds no
  key of the path you ticked. Connect a signing device that holds a key of
  this path.
- A warning icon whose tooltip starts with
  `The wallet descriptor is not registered on the device.`: Register the
  descriptor on it first. Go to **Settings** > **Wallet**, select
  **Register on device**, select the device, and confirm on it. Then open
  **Recovery** and build the transaction again, or open it from
  **Drafts & approvals** if it already has a signature.

</details>

### Next steps

- [Recover without Liana](https://docs.lianawallet.com/guides/recovery/recover-with-bitcoin-core/): Sweep or sign with Bitcoin Core when Liana cannot run or sign.
- [Find the descriptor](https://docs.lianawallet.com/guides/recovery/lost-descriptor/): Search every place where a copy of the descriptor can be.
