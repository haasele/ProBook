# Writing notes

Notes are plain Markdown files in `.probook/notes/`. You can open them with any editor.

## Views

`Ctrl+E` goes through them in this order:

1. **Live**: formatted while you type. Markdown marks only appear in the current line. Tables and pictures turn into source while the cursor is in them.
2. **Source**: everything as it is in the file
3. **Split**: source on the left, preview on the right
4. **Reading**: only the result

Markdown files from your code, such as a `README.md`, have the same views. They are only saved with `Ctrl+S`, though.

## What you can write

**Bold**, *italic*, ~~struck through~~ and `code` in the text.

- Lists
  - nested ones too
- [x] Tasks, done
- [ ] and open

> Quotes from texts

| Tables | work |
|:---|---:|
| aligned right | 42 |
| with `code` and **bold** | 7 |

### Callouts

> [!info] Note
> The first line is `> [!info] Note`. You can leave out the title.

> [!tip] Tip
> `hint`, `success` and `done` are green too.

> [!warning] Careful
> The same goes for `caution` and `attention`.

> [!danger] Danger
> The same goes for `error`, `bug` and `failure`.

> [!question] Question
> The same goes for `help`, `faq` and `important`.

## Links

```markdown
[[Citing code]]
[ProBook needs uv](https://docs.astral.sh/uv/)
![Description](../../images/window.png)
```

- `[[` suggests existing notes. The last part of the name is enough if it is unique.
- `Ctrl+click` opens the link. If the note doesn't exist yet, it is created.
- When you rename a note, the links in other notes are updated.

A picture stands alone on its line. ProBook shows files from your computer, not pictures from the web.

## Front matter

A file can begin with YAML between two lines of `---`, as many tools expect it:

```yaml
---
title: My note
tags: [draft]
---
```

ProBook shows it as a block of its own and never as text.

## Names

The file name of a new note follows its first line, without spaces and special characters: “My new File” becomes `MynewFile.md`. The sidebar still shows the line itself. A name you give with `F2` stays.

## Deleting

Deleted notes go to your system's trash.
