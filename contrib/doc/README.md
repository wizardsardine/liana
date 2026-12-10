# Guides copied from the documentation

`doc/RECOVER.md`, `doc/TRY.md` and `doc/USAGE.md` are written in the
[Liana documentation](https://docs.lianawallet.com). The files here are copies,
which [`sync.py`](sync.py) writes from the Markdown the documentation publishes
for each of its pages. `GUIDES`, at the top of the script, lists the pages each
guide copies.

Do not edit a copy here. Change the page in the
[documentation repository](https://github.com/wizardsardine/docs.lianawallet.com),
then update the copies once the site shows the change.

## Update the copies

```sh
python3 contrib/doc/sync.py
```

Commit the files it rewrites. The script needs Python 3.7 or later, and no
package.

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
| Link to another page | A link to that page on the site |

A sentence that names a component, such as "the tab" or "the accordion", stays
as the page wrote it.

The script stops on a component it does not know, so a page is never copied
with a piece missing. Give the component a Markdown form in `RENDERERS`.
