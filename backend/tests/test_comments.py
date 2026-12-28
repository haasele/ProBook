import subprocess

import pytest

from probook.api import App

PY = '''#!/usr/bin/env python
import os


class Customer:
    @property
    def discount(self):
        return 0.1


TEXT = """
one
two
"""


def price(x):
    return x
'''


@pytest.fixture
def app(tmp_path):
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    base = app.vault.root / "repositories/r"
    base.mkdir(parents=True)
    subprocess.run(["git", "init", "-q", str(base)], check=True)
    app.base = base
    return app


def sync(app, on=True, skip=()):
    p = app.call("cite.comments", {"on": on, "skip": list(skip)})
    if p.pop("dirty"):
        app.call("cite.comments_write", p)
        again = app.call("cite.comments", {"on": on, "skip": list(skip)})
        assert not again["dirty"], again  # a second run changes nothing
        return True
    return False


def note(app, name, *cites):
    app.call("note.write", {"name": name, "text": "\n\n".join(cites)})


def test_comment_follows_the_citation(app):
    f = app.base / "a.py"
    f.write_text(PY)
    note(app, "Home/One", "![[r:a.py::Customer.discount]]")
    note(app, "Two", "![[r:a.py::Customer.discount]]", "![[r:a.py::price]]", "```\n![[r:a.py::Customer]]\n```")
    assert sync(app)
    want = PY.replace("    @property", "    # Cited in [[Home/One]], [[Two]]\n    @property").replace("def price", "# Cited in [[Two]]\ndef price")
    assert f.read_text() == want
    app.call("note.rename", {"old": "Two", "new": "Three"})
    note(app, "Home/One", "nothing")
    sync(app)
    assert f.read_text() == want.replace("[[Home/One]], ", "").replace("Two", "Three")
    # Turning it off restores the file exactly.
    sync(app, on=False)
    assert f.read_text() == PY and not sync(app, on=False)


def test_line_citations_move_along(app):
    f = app.base / "a.py"
    f.write_text(PY)
    note(app, "N", "![[r:a.py#L7-L8]]", "![[r:a.py#L17-L18]]", "![[r:a.py]]", "![[r:a.py#L17@HEAD]]")
    code = [s.get("hash") for s in app.call("render", {"note": "N", "text": app.vault.read_note("N")})["segments"]]
    sync(app)
    text = app.vault.read_note("N")
    assert text.split("\n\n") == ["![[r:a.py#L9-L10]]", "![[r:a.py#L20-L21]]", "![[r:a.py]]", "![[r:a.py#L17@HEAD]]"]
    segs = app.call("render", {"note": "N", "text": text})["segments"]
    assert [s.get("hash") for s in segs][:3] == code[:3] and not any(s.get("stale") for s in segs)
    assert "Cited in" not in segs[2]["code"]
    assert f.read_text().startswith("#!/usr/bin/env python\n# Cited in [[N]]\nimport os")
    # Insert code above: comment and line citation stay with the code.
    f.write_text(f.read_text().replace("import os\n", "import os\nimport re\nimport sys\n"))
    sync(app)
    assert app.vault.read_note("N").startswith("![[r:a.py#L11-L12]]\n\n![[r:a.py#L22-L23]]")
    sync(app, on=False)
    assert "Cited in" not in f.read_text()
    assert app.vault.read_note("N").startswith("![[r:a.py#L9-L10]]\n\n![[r:a.py#L19-L20]]")


def test_never_in_strings_macros_or_jsx(app):
    files = {
        "a.py": (PY, "#L12"),
        "b.js": ("const a = `\nx\n`;\n", "#L2"),
        "c.c": ("#define A 1 + \\\n  2\n", "#L2"),
        "d.tsx": ("const a = <p>\n  hello\n</p>;\n", "#L2"),
        "e.json": ('{\n "a": 1\n}\n', "::a"),
        "f.sh": ("cat <<X\nhello\nX\n", "#L2"),
        "g.php": ("<p>\n", ""),
        "h.php": ("<?php\n$a = <<<X\nhello\nX;\n?>\n<b>\n", "#L3"),
        "i.php": ("<?php\n?>\n<b>\n", "#L3"),
    }
    for name, (text, _) in files.items():
        (app.base / name).write_text(text)
    note(app, "N", *[f"![[r:{n}{c}]]" for n, (_, c) in files.items()])
    sync(app)
    for name, (text, _) in files.items():
        assert (app.base / name).read_text() == text, name


def test_languages_and_directives(app):
    files = {
        "a.rs": ("/// Docs\n#[inline]\nfn f() {}\n", "::f", 2, "// Cited in [[N]]"),
        "b.ts": ("let x = 1;\n// eslint-disable-next-line\nexport function f() {}\n", "::f", 2, "// Cited in [[N]]"),
        "c.css": ("a { }\n.b {\n}\n", "::.b", 2, "/* Cited in [[N]] */"),
        "d.md": ("# One\r\n\r\n# Two\r\n", "::Two", 3, "<!-- Cited in [[N]] -->\r"),
        "e.toml": ("[a]\nx = 1\n[b]\n", "::b", 3, "# Cited in [[N]]"),
        "g.php": ("<?php\nnamespace A;\n\nclass K\n{\n    #[X]\n    public function f() {}\n}\n", "::K.f", 6, "    // Cited in [[N]]"),
        "h.php": ("<?php\ndeclare(strict_types=1);\n", "", 2, "// Cited in [[N]]"),
        "i.php": ("<h1>\n<?php\n/** Docs */\ntrait T {}\n?>\n", "#L4", 4, "// Cited in [[N]]"),
        "Makefile": ("all:\n", "", 1, "# Cited in [[N]]"),
    }
    for name, (text, *_) in files.items():
        (app.base / name).write_bytes(text.encode())
    note(app, "N", *[f"![[r:{n}{c[1]}]]" for n, c in files.items()])
    sync(app)
    for name, (text, _, line, comment) in files.items():
        want = text.split("\n")
        want.insert(line - 1, comment)
        assert (app.base / name).read_bytes().decode() == "\n".join(want), name


def test_foreign_and_unsaved_content_stays(app):
    f = app.base / "a.py"
    f.write_text("# Cited in [[By hand]]\ndef a():\n    pass\n")
    note(app, "N", "![[r:a.py::a]]")
    assert not sync(app, skip=[["r", "a.py"]])
    sync(app)
    assert f.read_text() == "# Cited in [[By hand]]\n# Cited in [[N]]\ndef a():\n    pass\n"
    sync(app, on=False)
    assert f.read_text() == "# Cited in [[By hand]]\ndef a():\n    pass\n"
    p = app.call("cite.comments", {"on": True, "skip": []})
    f.write_text("def a(): pass\n")
    p.pop("dirty")
    with pytest.raises(Exception, match="changed on disk"):
        app.call("cite.comments_write", p)
    assert f.read_text() == "def a(): pass\n"
