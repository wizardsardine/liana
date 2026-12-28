#!/usr/bin/env python3
"""Copy guides from the Liana documentation into `doc/`.

The guides listed in GUIDES are written in the documentation, which publishes
each of its pages as Markdown under `/md/`. This script reads those pages and
writes them here as plain Markdown: the components of the site become
headings, lists and quotes, and the links point to the site.

usage: sync.py [--check] [--source URL]

Without an option, rewrite the guides. With `--check`, write nothing, and
exit with 1 if a guide differs from what the script would write.

Requires Python 3.7 or later, and no package.
"""

import argparse
import difflib
import html
import http.client
import os
import posixpath
import re
import sys
import time
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from typing import Optional

SITE = "https://docs.lianawallet.com"
LICENCE = "https://creativecommons.org/licenses/by-sa/4.0/"

# Seconds between two requests: the site turns away a client that sends many
# in a row.
PAUSE = 5

# Each guide, its title, and the pages it copies. Without a title, the guide
# takes the title of its first page, and the other pages are its sections.
GUIDES = {
    "doc/LABELS.md": (None, ["guides/labels"]),
    "doc/RECOVER.md": (None, ["guides/recovery/recover-with-bitcoin-core"]),
    "doc/SIGNING_DEVICES.md": (
        None,
        [
            "devices",
            "devices/hot-key",
            "devices/ledger",
            "devices/coldcard",
            "devices/bitbox",
            "devices/jade",
            "devices/specter-diy",
            "devices/krux",
        ],
    ),
    "doc/TRY.md": (None, ["guides/recovery/signet"]),
    "doc/USAGE.md": (
        "Start using Liana",
        [
            "get-started/install",
            "get-started/verify-your-download",
            "learn/reproducible-builds",
            "developers/run-lianad",
            "guides/descriptor-backup",
            "guides/refresh-coins",
            "guides/recovery/spend-with-recovery-path",
        ],
    ),
}

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
README = "contrib/doc/README.md"

# The GitHub alert each type of callout becomes.
ALERTS = {"error": "CAUTION", "warn": "WARNING", "tip": "TIP", "info": "NOTE"}
# Components that only group what they hold.
WRAPPERS = {"Steps", "Step", "Accordions"}
# The attributes each component may carry. The copy drops those no renderer
# reads, which only style the site: the size of an image, the tab a reader
# picked.
ATTRIBUTES = {
    "Accordion": {"title"},
    "Accordions": set(),
    "Callout": {"type", "title"},
    "Card": {"title", "href"},
    "Cards": set(),
    "Figure": {"src", "alt", "caption", "width", "height"},
    "Step": set(),
    "Steps": set(),
    "Tab": {"value"},
    "Tabs": {"items", "groupId", "persist"},
    "Video": {"src", "caption"},
}

FENCE = re.compile(r"^(\s*)(`{3,}|~{3,})\s*(\S*)\s*(.*)$")
TAG = re.compile(r"^(\s*)<(/?)([A-Z][A-Za-z]*)(.*)$")
ATTRIBUTE = re.compile(r'\s*([A-Za-z]+)(?:="([^"]*)"|=\{[^}]*\})?\s*')
HEADING = re.compile(r"^(#{1,6}) (.+?)(?: \[#([^\]]+)\])?$")
INLINE_CODE = re.compile(r"(`[^`]*`)")
SITE_LINK = re.compile(r"\]\((/[^)\s]*)\)")
ANCHOR_LINK = re.compile(r"\]\(#([^)\s]+)\)")
# The tag that gives the first release a sentence holds for.
MIN_VERSION = re.compile(r'<MinVersion v="([0-9.]+)" />')


class Unsupported(Exception):
    """The page holds something this script cannot write as plain Markdown."""


@dataclass
class Line:
    text: str
    code: bool = False


@dataclass
class Heading:
    depth: int
    text: str
    # The anchor the documentation gives the heading, which its links use.
    anchor: Optional[str] = None


@dataclass
class Rule:
    """Closes the tabs written as sections whose headings have this depth."""

    depth: int


@dataclass
class Component:
    name: str
    attributes: dict
    indent: str = ""
    children: list = field(default_factory=list)


def escape(text):
    """Escape what Markdown would read as markup inside a sentence."""
    return re.sub(r"([\\`*_\[\]<])", r"\\\1", text)


def outside_code(text, pattern, replacement):
    """Apply a substitution to a line, except in its inline code."""
    parts = INLINE_CODE.split(text)
    parts[::2] = [pattern.sub(replacement, part) for part in parts[::2]]
    return "".join(parts)


def absolute(text):
    """Point the links to a page or an image of the documentation at the site."""
    return outside_code(text, SITE_LINK, lambda match: f"]({SITE}{match.group(1)})")


def read_attributes(name, source):
    """The attributes of a tag. One given without a text value reads as True."""
    attributes = {}
    position = 0
    while position < len(source):
        match = ATTRIBUTE.match(source, position)
        if not match or match.end() == position:
            raise Unsupported(f"cannot read the attributes of <{name}>: {source}")
        value = match.group(2)
        attributes[match.group(1)] = True if value is None else html.unescape(value)
        position = match.end()
    return attributes


def attribute(node, name, required=True):
    """The text of an attribute, or None when an optional one is absent."""
    value = node.attributes.get(name)
    if value is None and not required:
        return None
    if not isinstance(value, str) or not value:
        raise Unsupported(f"a <{node.name}> has no {name}, or not as text")
    return value


def parse(source):
    """Read the lines of a page into a tree of lines, headings and components."""
    root = Component("", {})
    stack = [root]
    fence = None
    lines = iter(source)
    for line in lines:
        children = stack[-1].children
        if fence:
            children.append(Line(line, code=True))
            closing = line.strip()
            if closing.startswith(fence) and set(closing) == {fence[0]}:
                fence = None
            continue

        match = FENCE.match(line)
        if match:
            indent, fence, language, options = match.groups()
            title = re.fullmatch(r'title="([^"]*)"', options)
            if options and not title:
                raise Unsupported(f"cannot read the code block options: {options}")
            if title:
                children += [Line(f"{indent}*{escape(title.group(1))}*"), Line("")]
            children.append(Line(f"{indent}{fence}{language}", code=True))
            continue

        line = outside_code(line, MIN_VERSION, r"(Liana \1+)")
        match = TAG.match(line)
        if match:
            indent, closing, name, rest = match.groups()
            while not rest.rstrip().endswith(">"):
                rest += " " + next(lines, ">").strip()
            rest = rest.rstrip()
            if closing:
                if rest != ">" or stack[-1].name != name:
                    raise Unsupported(f"unexpected </{name}>")
                stack.pop()
                continue
            alone = rest.endswith("/>")
            attributes = read_attributes(name, rest[: -2 if alone else -1])
            unknown = set(attributes) - ATTRIBUTES.get(name, set(attributes))
            if unknown:
                unknown = ", ".join(sorted(unknown))
                raise Unsupported(f"<{name}> has an unknown attribute: {unknown}")
            node = Component(name, attributes, indent)
            children.append(node)
            if not alone:
                stack.append(node)
            continue

        match = HEADING.match(line)
        if match:
            depth, text, anchor = match.groups()
            children.append(Heading(len(depth), text, anchor))
            continue

        # Outside code, a brace or a capitalized tag is a piece of the site.
        if re.search(r"<[A-Z]|(?<!\\)[{}]", INLINE_CODE.sub("", line)):
            raise Unsupported(f"cannot convert this line: {line.strip()}")
        children.append(Line(line))

    if fence or len(stack) > 1:
        raise Unsupported("a code block or a component is left open")
    return root.children


def components(node, name):
    """The children of a component that holds only `name` components."""
    found = []
    for child in node.children:
        if isinstance(child, Component) and child.name == name:
            found.append(child)
        elif not isinstance(child, Line) or child.text.strip():
            raise Unsupported(f"<{node.name}> holds something else than <{name}>")
    return found


def headings(items):
    """Every heading of a tree, however deep."""
    for item in items:
        if isinstance(item, Heading):
            yield item
        elif isinstance(item, Component):
            yield from headings(item.children)


def trimmed(lines):
    """Drop the blank lines around a block, and the indentation it shares."""
    while lines and not lines[0].text.strip():
        lines = lines[1:]
    while lines and not lines[-1].text.strip():
        lines = lines[:-1]
    margins = [
        len(line.text) - len(line.text.lstrip()) for line in lines if line.text.strip()
    ]
    margin = min(margins, default=0)
    return [Line(line.text[margin:], line.code) for line in lines]


def prefixed(lines, prefix):
    """Put a prefix before each line, without trailing space on a blank one."""
    return [Line((prefix + line.text).rstrip(), line.code) for line in lines]


def render(items, shift=0, nested=False):
    """Write a tree as plain Markdown. `nested` is true in a list or a quote."""
    output = []
    for item in items:
        if isinstance(item, Line):
            output.append(item if item.code else Line(absolute(item.text)))
        elif isinstance(item, Heading):
            if nested:
                raise Unsupported(f"a heading sits in a list or a quote: {item.text}")
            depth = min(6, item.depth + shift)
            output.append(Heading(depth, absolute(item.text), item.anchor))
        elif item.name in WRAPPERS:
            output += render(item.children, shift, nested)
        elif item.name in RENDERERS:
            output += RENDERERS[item.name](item, shift, nested)
        else:
            raise Unsupported(f"<{item.name}> has no Markdown form yet")
    return output


def callout(node, shift, nested):
    """A GitHub alert, or a labelled quote where GitHub draws no alert."""
    kind = ALERTS.get(attribute(node, "type", required=False) or "info")
    if not kind:
        raise Unsupported(f"unknown callout type: {node.attributes['type']}")
    title = attribute(node, "title", required=False)
    if nested or node.indent:
        label = f"{kind.capitalize()}: {title}" if title else kind.capitalize()
        head = [Line(f"**{escape(label)}**"), Line("")]
    else:
        head = [Line(f"[!{kind}]")]
        if title:
            head += [Line(f"**{escape(title)}**"), Line("")]
    body = trimmed(render(node.children, shift, nested=True))
    return prefixed(head + body, f"{node.indent}> ")


def tabs(node, shift, nested):
    """One list item per tab, or one section per tab when the tabs hold headings."""
    if node.indent:
        raise Unsupported("tabs sit in a list")
    entries = components(node, "Tab")
    depths = [heading.depth for heading in headings(entries)]
    output = []
    if depths and not nested:
        depth = min(6, min(depths) + shift)
        for tab in entries:
            output.append(Heading(depth, escape(attribute(tab, "value"))))
            output += render(tab.children, shift + 1)
        return output + [Rule(depth)]
    for tab in entries:
        body = trimmed(render(tab.children, shift, nested=True))
        # The pages write their lists with `-`: `*` keeps a list next to the
        # tabs from joining them.
        output += [Line(f"* **{escape(attribute(tab, 'value'))}**"), Line("")]
        output += prefixed(body, "  ") + [Line("")]
    return output


def accordion(node, shift, nested):
    """A section the reader opens. GitHub draws `<details>` as one."""
    summary = f"<summary>{html.escape(attribute(node, 'title'))}</summary>"
    return [
        *prefixed([Line("<details>"), Line(summary)], node.indent),
        Line(""),
        *render(node.children, shift, nested),
        Line(""),
        Line(f"{node.indent}</details>"),
    ]


def cards(node, shift, nested):
    """One list item per card: the link, then what the card says about it."""
    output = []
    for card in components(node, "Card"):
        words = []
        for child in card.children:
            if not isinstance(child, Line):
                raise Unsupported("a <Card> holds something else than text")
            words += child.text.split()
        item = f"- [{escape(attribute(card, 'title'))}]({attribute(card, 'href')})"
        output.append(Line(absolute(item + (": " + " ".join(words) if words else ""))))
    return output


def figure(node, shift, nested):
    """The image, served by the site, then its caption."""
    alt = escape(attribute(node, "alt", required=False) or "")
    lines = [Line(f"![{alt}]({attribute(node, 'src')})")]
    caption = attribute(node, "caption", required=False)
    if caption:
        lines += [Line(""), Line(f"*{escape(caption)}*")]
    return [Line(absolute(line.text)) for line in prefixed(lines, node.indent)]


def video(node, shift, nested):
    """A link: GitHub plays no video from another site."""
    caption = attribute(node, "caption", required=False)
    label = f"Video: {escape(caption)}" if caption else "Video"
    return [Line(absolute(f"{node.indent}[{label}]({attribute(node, 'src')})"))]


RENDERERS = {
    "Callout": callout,
    "Tabs": tabs,
    "Accordion": accordion,
    "Cards": cards,
    "Figure": figure,
    "Video": video,
}


def slug(text, seen):
    """The anchor GitHub gives a heading, numbered when the file repeats it."""
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"\\(.)|[`*]", r"\1", text)
    base = re.sub(r"[^\w\- ]", "", text.lower()).replace(" ", "-")
    anchor = base
    while anchor in seen:
        seen[base] += 1
        anchor = f"{base}-{seen[base]}"
    seen[anchor] = 0
    return anchor


def finish(pages):
    """Join the pages of a guide: anchors, the links to them, blank lines."""
    seen = {}
    anchors = []
    for items in pages:
        anchors.append({})
        for item in items:
            if isinstance(item, Heading):
                anchor = slug(item.text, seen)
                if item.anchor:
                    anchors[-1][item.anchor] = anchor

    def local(match, known):
        if match.group(1) not in known:
            raise Unsupported(
                f"a link points to #{match.group(1)}, which no heading has"
            )
        return f"](#{known[match.group(1)]})"

    # The anchors of a page are its own: its links are read with them.
    lines = []
    for items, known in zip(pages, anchors):
        for item in items:
            if isinstance(item, Rule):
                lines += [Line(""), item, Line("")]
            elif isinstance(item, Line) and item.code:
                lines.append(item)
            else:
                text = outside_code(
                    item.text, ANCHOR_LINK, lambda match: local(match, known)
                )
                if isinstance(item, Heading):
                    lines += [Line(""), Heading(item.depth, text), Line("")]
                else:
                    lines.append(Line(text.rstrip()))

    output = []
    for index, line in enumerate(lines):
        if isinstance(line, Rule):
            # Without the rule, what follows the tabs reads as part of the last
            # one. A shallower heading, or the end of a section, closes it too.
            rest = [
                item
                for item in lines[index + 1 :]
                if isinstance(item, Rule) or item.text
            ]
            following = rest[0] if rest else Rule(0)
            if isinstance(following, Rule) or following.text.strip() == "</details>":
                continue
            if isinstance(following, Heading) and following.depth < line.depth:
                continue
            line = Line("---")
        elif isinstance(line, Heading):
            line = Line("#" * line.depth + " " + line.text)
        if line.code or line.text or (output and output[-1]):
            output.append(line.text)
    while output and not output[-1]:
        output.pop()
    return "\n".join(output) + "\n"


def fetch(address):
    """The text at an address. The site is given three tries to answer."""
    request = urllib.request.Request(address, headers={"User-Agent": "liana-doc-sync"})
    for wait in (5, 20, 0):
        try:
            with urllib.request.urlopen(request, timeout=20) as reply:
                return reply.read().decode("utf-8")
        except (OSError, ValueError, http.client.HTTPException) as error:
            failure = error
            time.sleep(wait)
    sys.exit(f"cannot read {address}: {failure}")


def fetch_pages(source):
    """The Markdown of every page the guides copy, one request per page."""
    pages = dict.fromkeys(page for _, names in GUIDES.values() for page in names)
    remote = not source.startswith("file:")
    for number, page in enumerate(pages):
        if remote and number:
            time.sleep(PAUSE)
        pages[page] = fetch(f"{source.rstrip('/')}/md/{page}.md")
    return pages


def read_page(text):
    """Split the Markdown of a page: its title, description, address and body."""
    lines = text.replace("\r\n", "\n").split("\n")
    head = [line for line in lines[:6] if line]
    if len(head) < 2 or not head[0].startswith("# "):
        raise Unsupported("the page does not start with its title")
    description = head[1][2:] if head[1].startswith("> ") else None
    link = head[2 if description else 1]
    if not link.startswith("Source: "):
        raise Unsupported("the page does not give its address")
    return head[0][2:], description, link, lines[lines.index(link) + 1 :]


def build(guide, title, pages, texts):
    """The text of a guide, from the Markdown of the pages it copies."""
    readme = posixpath.relpath(README, posixpath.dirname(guide))
    notice = [
        Line("> [!NOTE]"),
        Line(
            f"> This file is a copy of the [Liana documentation]({SITE}/). Do not"
            f" edit it: [`{README}`]({readme}) says how to update it. Its text is"
            f" under [CC BY-SA 4.0]({LICENCE})."
        ),
        Line(""),
    ]
    rendered = []
    if title:
        rendered.append([Heading(1, title), *notice])
    for number, page in enumerate(pages):
        try:
            name, description, link, body = read_page(texts[page])
            first = not title and not number
            items = [Heading(1 if first else 2, name)]
            if first:
                items += notice
            if description:
                items += [Line(description), Line("")]
            items += [Line(link), Line("")]
            rendered.append(items + render(parse(body), shift=0 if first else 1))
        except Unsupported as error:
            sys.exit(f"{page}: {error}")
    try:
        return finish(rendered)
    except Unsupported as error:
        sys.exit(f"{guide}: {error}")


def main():
    parser = argparse.ArgumentParser(
        description="Copy guides from the Liana documentation."
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="write nothing, and fail if a guide is out of date",
    )
    parser.add_argument(
        "--source",
        default=SITE,
        metavar="URL",
        help="read the pages from another address, such as a local build (file://...)",
    )
    args = parser.parse_args()
    if urllib.parse.urlsplit(args.source).scheme not in ("http", "https", "file"):
        parser.error("--source takes an address, such as file:///path/to/out")

    texts = fetch_pages(args.source)
    stale = []
    for guide, (title, pages) in GUIDES.items():
        path = os.path.join(ROOT, guide)
        expected = build(guide, title, pages, texts)
        current = ""
        if os.path.exists(path):
            with open(path, encoding="utf-8") as file:
                current = file.read()
        if current == expected:
            print(f"{guide}: up to date")
        elif args.check:
            stale.append(guide)
            sys.stdout.writelines(
                difflib.unified_diff(
                    current.splitlines(keepends=True),
                    expected.splitlines(keepends=True),
                    guide,
                    "what the documentation gives",
                )
            )
        else:
            with open(path, "w", encoding="utf-8", newline="\n") as file:
                file.write(expected)
            print(f"{guide}: updated")
    if stale:
        # Printed with the diffs: a CI log can show a line of the error output
        # before lines printed earlier.
        print(
            f"Out of date: {', '.join(stale)}."
            f" Run `python3 contrib/doc/sync.py` and commit the result."
        )
        sys.exit(1)


if __name__ == "__main__":
    main()
