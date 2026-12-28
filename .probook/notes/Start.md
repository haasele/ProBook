# ProBook

A Markdown notebook that doesn't copy your code but **cites** it. When the code changes, the note shows the new version right away.

![A note with cited code in the ProBook window](../images/window.png)

This documentation is a ProBook notebook itself. The project code you see in it is cited from this very repository.

## Two parts

> [!tip] I want to use ProBook
> Go to the [[Guide]]. New here? Start with [[Getting started]].

> [!info] I want to work on ProBook
> Go to [[Development]]. [[Architecture]] gives the overview.

## What a citation looks like

The note contains just this one line:

```markdown
![[probook:examples/cart.py::shipping]]
```

What you see is the current code:

![[probook:examples/cart.py::shipping]]

From here you can jump to the file, copy the code, see its history or run it. More in [[Citing code]].
