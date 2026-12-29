# Citing code

A citation points to code instead of copying it. It stands alone on its line.

## Three forms

**A symbol**, meaning a function, class or method. This is the best choice because it stays right even when lines are added above it:

![[probook:examples/cart.py::Cart.total]]

**Lines**, when no symbol fits:

![[probook:examples/discount.ts#L16-L20]]

**A whole file:**

![[probook:examples/invoice.php]]

## Syntax

```text
![[repo:path/file.py::Class.method]]       symbol
![[repo:path/file.py#L3-L9]]               lines
![[repo:path/file.py]]                     whole file
![[repo:path/file.py::function@v1.0]]      fixed to a tag or commit
```

You don't have to type this:

- `![[` suggests repositories, files and symbols.
- Clicking a symbol in the sidebar inserts its citation.
- In a code file: select lines, right-click, **Copy citation**.
- In a terminal: `probook cite path/file.py::function`

> [!info] Which languages have symbols?
> Python, Rust, JavaScript, TypeScript, Go, Java, C, C++ and PHP. Also headings in Markdown, sections in TOML, top-level keys in JSON and YAML, and rules in CSS. Cite anything else by lines or as a whole file.

## The same name twice

Some names exist more than once in a file. The first one keeps its name, the others get an addition:

```text
![[shop:cart.py::Cart.total]]              the property itself
![[shop:cart.py::Cart.total.setter]]       its setter, also .deleter
![[shop:cart.py::parse(2)]]                the second parse
```

The sidebar and `probook symbols FILE` show the exact names.

## When the code changes

The note always shows the current code. But your text next to it can go out of date. So ProBook remembers which version you reviewed and marks citations that changed since, in every view except the source view.

1. Read whether your text is still right, and adjust it.
2. Click **Mark as reviewed** on the card.

In a terminal, `probook check` finds all broken, changed and unreviewed citations, see [[Command line]].

> [!info] Notes written outside of ProBook
> When you save a citation in ProBook, its code counts as reviewed. If you write the note with another editor, ProBook cannot know which version you had in mind. The citation then says “Not reviewed yet” until you mark it. Opening the note is not enough.

## What the check cannot see

Only the cited lines count, not what they use. An example:

```python
RATE = 0.19

def gross(net):
    return net * (1 + RATE)
```

A note cites `gross` and says “we add 19 %”. If `RATE` becomes `0.07`, nothing is marked, because `gross` itself is the same as before. The same goes for functions that it calls, base classes and settings.

> [!warning] Cite every place that your text talks about
> If your text names a value, cite the line with that value too, such as `![[shop:cart.py#L1]]`. A change there is then marked.

## History

The history of a citation only shows commits that changed exactly this part, not every change to the file.

## Comments in the code

If you like, ProBook writes above every cited place which notes mention it:

```python
# Cited in [[Citing code]], [[Start]]
def shipping(total): ...
```

That way people without ProBook also see that there is an explanation. Turn it on for each notebook in *Settings → This notebook*. When you turn it off, the comments disappear again.

> [!warning] This changes your source files
> Git shows the comments as normal changes.

## More repositories

The icon next to **Code** in the sidebar adds another repository as a Git submodule. You can then cite it by its name.
