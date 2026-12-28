# Export and bundles

## As PDF

Right-click in the note, **Render page…**. The PDF has the colors of your theme and shows the code as it is now. You find it in `~/.cache/probook/render`.

This needs Chromium or Chrome. Without a browser you get an HTML file.

## Bundles

A bundle freezes the whole notebook: every citation becomes fixed code from a certain commit. So each version of your software has exactly the documentation that fits it.

1. Right-click in the note, **Create bundle…**
2. Give it a name, such as `v1.0`
3. Name a tag or commit for each repository. If you leave it out, the last commit is used.

The result is in `bundles/v1.0/` as plain Markdown that is readable without ProBook. The Git tag `bundle/v1.0` is created too.

> [!warning] All citations have to be right
> If ProBook can't find a citation in the chosen commit, no bundle is created. `probook check` shows beforehand what is broken today.

## Fixing a single citation

Add `@v1.0` to a citation, and it always shows that version. This suits sentences like “This is how it worked until version 1.0”.
