# Code comments

If you like, cited code says above it which notes explain it. ProBook changes source files for this, so it has to be especially careful.

## Plan first, then write

`plan` changes nothing and returns all new texts. `write` only writes them if nobody has changed anything since.

![[probook:backend/probook/comments.py::write]]

## The rules

1. ProBook only removes comments that it wrote itself and noted in its record.
2. `_harmless` compares the syntax tree before and after. If the comment would land in a string, macro or JSX text, none is written.
3. A comment moves the lines below it. Citations by line in the notes are adjusted in the same step.
4. Files with unsaved changes wait.

![[probook:backend/probook/comments.py::_harmless]]

## When it runs

After a change, the window waits a moment so that not every key press writes files. In the terminal interface, `comments_later` does the same.

> [!info] No comment is written for
> fixed citations, JSON, unknown file types, and citations by line in languages without a syntax tree.
