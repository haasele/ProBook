# Running code

Citations and code blocks run right in the note. The output appears below them.

| Where | How |
|---|---|
| Window | the play button on the card, or `Ctrl+Enter` inside a block |
| Terminal interface | click **Run**, or select the card and press `R` |

> [!danger] No sandbox
> Code runs with your permissions. That's why ProBook asks before the first run. Only confirm what you understand.

## Try it

### Python blocks share variables

```python
prices = {"Notebook": 12.90, "Fountain pen": 24.50, "Ink": 4.95}
```

```python
dearest = max(prices, key=prices.get)
f"{dearest} for {prices[dearest]:.2f} €"
```

Run both in order. The value of the last line appears by itself, as in other notebooks.

### With packages of your own

A PEP 723 header names the packages. The block then runs on its own:

```python
# /// script
# dependencies = ["rich"]
# ///
from rich.table import Table
from rich.console import Console

table = Table("Language", "runs with")
for row in [("Python", "uv"), ("TypeScript", "bun"), ("PHP", "php")]:
    table.add_row(*row)
Console().print(table)
```

### Running citations

This file adds up a shopping cart:

![[probook:examples/cart.py]]

TypeScript and JavaScript run with bun:

![[probook:examples/discount.ts]]

And PHP:

![[probook:examples/invoice.php]]

### Shell

```bash
echo "This notebook has $(find notes -name '*.md' | wc -l) notes"
```

## Languages

Python, JavaScript, TypeScript, PHP, shell (`bash`, `zsh`, `fish`), Ruby, Lua and Perl. The program for each has to be installed.

## In which environment?

- **Code blocks** run in the notebook.
- **Citations** run in the project of their file. There, Python uses `uv.lock`, `.venv`, `pyproject.toml` or `requirements.txt`, PHP uses `vendor/autoload.php` and bun the installed `node_modules`.

ProBook never installs anything in your project without asking.

> [!question] Why is there no output?
> A citation of a single function only defines it, nobody calls it. ProBook tells you so. Cite the whole file, or call the function in a block of its own.

ProBook stops code after 60 seconds. Python code from citations or with its own package header gets 5 minutes, because uv has to download packages the first time.
