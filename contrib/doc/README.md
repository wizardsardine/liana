# Guides copied from the documentation

Some guides of `doc/` are written in the
[Liana documentation](https://docs.lianawallet.com): `LABELS.md`, `RECOVER.md`,
`SIGNING_DEVICES.md`, `TRY.md` and `USAGE.md`. The files here are copies, which
[`sync.py`](sync.py) writes from the Markdown the documentation publishes for
each of its pages. `GUIDES`, at the top of the script, lists the pages each
guide copies.

Do not edit a copy here. Change the page in the
[documentation repository](https://github.com/wizardsardine/docs.lianawallet.com),
then update the copies once the site shows the change.

## Update the copies

```sh
python3 contrib/doc/sync.py
```

Commit the files it rewrites. The script needs Python 3.7 or later, and no
package. It reads one page every five seconds, so a run takes about a minute.

## The nightly check

[`doc-sync.yml`](../../.github/workflows/doc-sync.yml) runs
`python3 contrib/doc/sync.py --check` every night, and on a pull request that
changes a copy, the script or the workflow. It fails when a copy differs
from what the script would write, and it prints the difference. That happens
when a page changed in the documentation, a Liana release included, since the
pages carry the number of the current release, or when a copy was edited here.
The check pushes nothing and opens no pull request: update the copies as above,
and open one.

## What a copy keeps

The site draws its pages with components. A copy keeps their content as plain
Markdown:

| On the site | In the copy |
|---|---|
| Callout | A GitHub alert, such as `> [!TIP]`, with its title in bold. In a list, a quote with its label in bold |
| Numbered steps | Their headings, without the numbers |
| Tabs | One list item per tab, or one section per tab when the tabs hold headings |
| Accordion | `<details>` |
| Cards | A list of links |
| Image | The image, served by the site, then its caption |
| Video | A link to the video |
| Release tag, such as "Liana 16.0+" | The same words in brackets: `(Liana 16.0+)` |
| Link to another page | A link to that page on the site |

A sentence that names a component, such as "the tab" or "the accordion", stays
as the page wrote it.

The script stops on a component it does not know, so a page is never copied
with a piece missing. Give the component a Markdown form in `RENDERERS`.

## Copy another guide

Add the guide and its pages to `GUIDES`, and its path to the `paths` of
[`doc-sync.yml`](../../.github/workflows/doc-sync.yml), then update the copies.
