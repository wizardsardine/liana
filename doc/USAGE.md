# Start using Liana

This guide moved to the [Liana documentation](https://docs.lianawallet.com/). These pages replace it:

- [Install Liana](https://docs.lianawallet.com/get-started/install/): Download Liana for Linux, macOS, or Windows, and install it.
- [Verify your download](https://docs.lianawallet.com/get-started/verify-your-download/): Check that the file you downloaded is the file Wizardsardine published.
- [Create your first wallet](https://docs.lianawallet.com/get-started/first-wallet/): Select a template, add a key for each spending path, and set the timelock of the recovery path.
- [Run lianad](https://docs.lianawallet.com/developers/run-lianad/): Start the Liana daemon without a window on Bitcoin Core or an Electrum server, check that it answers, and open its wallet in Liana.
- [Configure lianad](https://docs.lianawallet.com/developers/configuration/): Every key lianad reads from its TOML file, with its type, its default and the values it accepts.
- [Use liana-cli](https://docs.lianawallet.com/developers/liana-cli/): Send one JSON-RPC command to a running lianad from a shell, and read the reply.
- [Store the descriptor](https://docs.lianawallet.com/guides/descriptor-backup/): Pick the private places that hold your encrypted descriptor backup.
- [Refresh coins](https://docs.lianawallet.com/guides/refresh-coins/): Send coins back to your own wallet so that their timelock starts over.
- [Signing devices](https://docs.lianawallet.com/devices/): Find your signing device, check its firmware, and register the Liana descriptor on it.
- [Recover in Liana](https://docs.lianawallet.com/guides/recovery/spend-with-recovery-path/): Sign with a recovery key and send the coins whose timelock has expired to a wallet you control.
- [Recover without Liana](https://docs.lianawallet.com/guides/recovery/recover-with-bitcoin-core/): Sweep a Liana wallet with Bitcoin Core, and sign it with a Coldcard, a Krux or your key's seed phrase.
- [Reproduce a release](https://docs.lianawallet.com/developers/reproducible-builds/): Rebuild a published Liana release from source and check that you get the same bytes.
