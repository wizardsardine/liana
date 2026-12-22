# Add labels

> [!NOTE]
> This file is a copy of the [Liana documentation](https://docs.lianawallet.com/). Do not edit it: [`contrib/doc/README.md`](../contrib/doc/README.md) says how to update it. Its text is under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

Name your addresses, coins and transactions to ease coin control and protect your privacy.

Source: https://docs.lianawallet.com/guides/labels/

## Label an address

Enter the label of a new address when you generate it (Liana 15.0+),
as in [Receive your first bitcoin](https://docs.lianawallet.com/get-started/receive/). To change it before
the address receives a payment:

### List the addresses awaiting a payment

Select **Receive**, then select
**Previously generated addresses still awaiting deposit**. An address without
a label reads `(No label)`.

### Open the Edit label window

Select the pencil icon next to the label.

### Save the new label

Enter the label, then select **Save**.

[Video: Open the addresses awaiting deposit, select the pencil icon, and save the new label.](https://docs.lianawallet.com/videos/guides/labels/edit-address-label.mp4)

## Label a coin

### Expand the coin

Select **Coins/UTXOs**, then select the coin.

### Open the label field

Select the pencil icon next to the coin's label.

### Save the label

Enter the label, then select **Save**.

[Video: Select Edit label on the expanded coin, enter the label, and select Save. The coin list then shows it in place of the From line.](https://docs.lianawallet.com/videos/guides/labels/label-coin.mp4)

## Label a payment or a transaction

### Open the payment

On the **Dashboard**, select the payment under **Payment history**. For the
whole transaction, select **Transactions**, then select the transaction.

> [!TIP]
> **Labeling a payment you sent?**
>
> That payment already has a label: the **Payment label**
> [you entered for its recipient](https://docs.lianawallet.com/guides/send/#describe-the-payment) when you
> sent it. Follow these steps only to change it.

### Open the label field

Select the pencil icon next to the label.

### Save the label

Enter the label, then select **Save**.

![A transaction of Family savings with its label field open, Exchange withdrawal entered, and the Save and Cancel buttons next to the Confirmed pill.](https://docs.lianawallet.com/images/guides/labels/transaction-label-edit.webp)

*Enter the label and select Save. Empty the field and save to delete it.*

A label names the item you enter it on:

- **A transaction with one payment:** The payment and the transaction each
  have a label. The transaction shows the label of its payment until you give
  it its own. A label you enter on the transaction does not name the payment.
- **A transaction with several payments:** Each payment has its own label, and
  the transaction has a separate one.
- **An incoming payment:** Its label is also the label of the coin it created.

## Read a default label

A coin, payment or transaction you have not labeled shows a default label,
taken from a related item (Liana 16.0+). An info icon next to it says
where the label comes from, in a message such as
`This label was inherited from the one assigned to its address. You can change it anytime.`
Your own label always replaces it, as
[Edit or delete a label](#edit-or-delete-a-label) shows.

![Part of Coins/UTXOs in Family savings, with the tooltip This label was inherited from the one assigned to its address. You can change it anytime. open above the From Car insurance coin.](https://docs.lianawallet.com/images/guides/labels/default-label-tooltip.webp)

*The info icon says where a default label comes from.*

A payjoin is a transaction that also spends coins from outside the wallet. In
**Transactions**, Liana marks one with a **Payjoin** pill.

| The coin is | It shows by default | Example |
| --- | --- | --- |
| Received from someone else, payjoin included | The label of its address | Address `Salary`: the coin shows `Salary` |
| The change of a payment to one recipient | The label of that payment | Payment `Rent`: the change shows `Rent` |
| The change of a payment to several recipients | The label of the transaction | Transaction `Payroll`: the change shows `Payroll` |
| The change of a payjoin you sent | The label of the transaction | Transaction `Shop`: the change shows `Shop` |
| Moved to yourself from one coin | The label shown on that coin | A `Salary` coin moved: the new coin shows `Salary` |
| Consolidated from coins that all show the same label | That label | Two `Salary` coins: `Salary` |
| Consolidated from coins whose labels differ | `(No label)` | A `Salary` coin and a `Rent` coin: `(No label)` |

A payment to someone else gets no default label.

| The transaction | It shows by default | Example |
| --- | --- | --- |
| Receives one payment | The label shown on the coin it creates | Address `Salary`: the transaction shows `Salary` |
| Receives several payments | `(No label)` | Addresses `Salary` and `Bonus`: `(No label)` |
| Pays one recipient | The label of that payment | Payment `Rent`: the transaction shows `Rent` |
| Pays several recipients | `(No label)` | Payments `Rent` and `Gym`: `(No label)` |
| Moves coins to yourself | `(No label)`, while its new coins take one | A `Salary` coin moved: the transaction shows `(No label)` |

When you create a consolidation, the new coin gets a copy of its
**Transaction label** as its own label, not as a default. With
**Transaction label** left empty, the new coin follows the consolidation rows
of the table.

A coin moved to yourself takes the label shown on the coin it spends, so a
label travels down a whole chain of moves. A `Salary` coin moved three times
gives three new coins that all show `Salary`. Three cases change the chain:

- **You label a coin in the chain:** The coins moved from it afterwards show
  the new label. Once you label one of the moved `Salary` coins `Savings`, the
  coins moved from it show `Savings`.
- **The chain goes through a consolidation:** The new coin follows the
  consolidation rows of the table. If the labels of the spent coins differ, it
  shows `(No label)`, and so do the coins moved from it.
- **You change a label after the moves:** The new text travels down the whole
  chain, to the coins that already exist, until it reaches a coin that has its
  own label. Once you relabel the first `Salary` coin `Wage`, the coins moved
  from it show `Wage`, until the coin you labeled `Savings`.

## Edit or delete a label

Select the pencil icon next to a coin, payment or transaction label. Change the
text and select **Save**, or select **Cancel** to keep the old label. To delete
the label, empty the field, then select **Save**.

![A transaction of Family savings with a pencil icon next to its label, Sale of the old car, and a Confirmed pill. Under 2 payments, the label field of a payment holds Old car sold to Emma, next to the Save and Cancel buttons.](https://docs.lianawallet.com/images/guides/labels/payment-label-edit.webp)

*The pencil icon next to a label opens its field, with Save and Cancel.*

<details>
<summary>Save stays inactive?</summary>

- `Invalid label length, must be 80 bytes or less`: A label holds 80 bytes at
  most (Liana 15.0+). Shorten it. A plain Latin letter takes 1 byte.
  An accented letter such as `é` takes 2 bytes. Most emoji take 4 bytes or
  more.
- An empty address label: Liana lets you change an address label but not
  delete it. Enter a label, or select **Cancel** to keep the old one.

</details>

## Back up your labels

**Settings** > **Import/export** offers two files that contain all your labels:

- **Export wallet:** A wallet backup file with the descriptor, the labels, the
  key aliases and the drafts. Liana imports it back.
- **BIP 329 labels:** The labels alone, in the
  [BIP 329](https://github.com/bitcoin/bips/blob/master/bip-0329.mediawiki)
  format that other wallets import. Liana proposes the file name
  `liana-labels-<date>.jsonl`.

> [!WARNING]
> **Neither file is encrypted**
>
> Both files list your addresses, transaction IDs and
> [outpoints](https://docs.lianawallet.com/learn/glossary/#outpoint) next to what you wrote about them.
> Anyone who reads them learns your history. Store them like the descriptor
> backup. See [Privacy](https://docs.lianawallet.com/learn/privacy/).

### Open Import/export

Select **Settings**, then select **Import/export**.

![The Import/export settings of Family savings: Encrypted descriptor, Export wallet and Import wallet, then BIP 329 labels, Transactions table and Descriptor only - plain-text under Other formats.](https://docs.lianawallet.com/images/guides/labels/settings-import-export.webp)

*Export wallet puts your labels in the wallet backup file. BIP 329 labels exports them alone, for another wallet.*

### Select the export

Select **Export wallet** or **BIP 329 labels**.

### Save the file

In the file dialog, select where to save the file. Liana writes it there and
shows `Export successful!`.

## Restore your labels on another computer

Restore your labels from the wallet backup file, not from the BIP 329 file. The
steps depend on the backend:

* **Bitcoin Core or an Electrum server**

  Liana keeps the labels in its database on this computer only. The wallet
  backup file carries them to another one:

  - **The wallet is not on the other computer yet:** Add it from its wallet
    backup file. Liana imports the labels with it.
  - **The wallet is already there:** Select **Settings** > **Import/export** >
    **Import wallet**, then select the file. Liana refuses a file whose
    descriptor or network differs from the open wallet.

  If a label in the file differs from the one Liana holds for the same item,
  Liana asks `Labels conflict, what do you want to do?`:

  - **Overwrite:** Liana writes every label from the file. Where the two differ,
    the file wins.
  - **Ignore:** Liana imports no label from the file and keeps yours.

  Liana asks the same question for the key aliases, as
  `Aliases conflict, what do you want to do?`.

* **Liana Connect**

  Log in to the same wallet on another computer. Liana Connect stores each label
  with the wallet, so the labels are there. If **Import wallet** shows
  `Restore to a Liana-connect backend is not yet supported!`, log in instead.

## Next steps

- [Use coin control](https://docs.lianawallet.com/guides/coin-control/): Tell your coins apart by their labels when you pick them.
- [Send bitcoin](https://docs.lianawallet.com/guides/send/): Label each recipient as you build the payment.
