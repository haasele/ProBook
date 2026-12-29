"""Looks into SQLite files. Reads only: neither the file nor its folder is changed."""
import sqlite3
import time
from contextlib import closing
from pathlib import Path

HEADER = b"SQLite format 3\0"
PAGE = 200  # rows per answer
CUT = 500  # characters per cell
SECONDS = 3  # a view may compute forever


def is_database(file: Path) -> bool:
    with file.open("rb") as f:
        return f.read(len(HEADER)) == HEADER


def _connect(file: Path) -> sqlite3.Connection:
    with file.open("rb") as f:
        wal = f.read(20)[18:19] == b"\2"
    # SQLite creates two files next to a database in WAL mode, even to read it. Without a -wal file
    # everything is in the main file, and `immutable` reads just that.
    alone = wal and not Path(f"{file}-wal").exists()
    db = sqlite3.connect(f"{file.resolve().as_uri()}?mode=ro{'&immutable=1' if alone else ''}", uri=True, timeout=2)
    db.text_factory = lambda b: b.decode("utf-8", "replace")
    db.execute("PRAGMA trusted_schema = OFF")
    return db


def _query(db: sqlite3.Connection, sql: str, *args) -> list[tuple]:
    end = time.monotonic() + SECONDS
    db.set_progress_handler(lambda: time.monotonic() > end, 10_000)
    return db.execute(sql, args).fetchall()


def _quote(name: str) -> str:
    return '"' + name.replace('"', '""') + '"'


def _cell(column: str) -> str:
    """Long values are cut inside SQLite, so they never get into memory."""
    c = _quote(column)
    return f"CASE typeof({c}) WHEN 'blob' THEN 'BLOB, ' || length({c}) || ' bytes' WHEN 'text' THEN substr({c}, 1, {CUT}) ELSE {c} END"


def read(file: Path, table: str | None = None, offset: int = 0) -> dict:
    """All tables and views, and one page of `table` (or of the first one). `total` is None if counting takes too long."""
    with closing(_connect(file)) as db:
        tables = [{"name": n, "view": kind == "view"} for n, kind in _query(
            db, r"SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite\_%' ESCAPE '\' ORDER BY type, name")]
        names = [t["name"] for t in tables]
        out = {"tables": tables, "table": None, "columns": [], "rows": [], "offset": 0, "page": PAGE, "total": 0}
        if not names:
            return out
        table = table if table in names else names[0]
        source, offset = _quote(table), max(offset, 0)
        columns = [{"name": n, "type": kind, "key": bool(key)} for n, kind, key in _query(db, "SELECT name, type, pk FROM pragma_table_info(?)", table)]
        try:
            rows = _query(db, f"SELECT {', '.join(_cell(c['name']) for c in columns)} FROM {source} LIMIT {PAGE} OFFSET ?", offset)
        except sqlite3.OperationalError as e:
            if "interrupted" in str(e):
                raise ValueError(f"{table} takes too long to read") from None
            raise
        try:
            total = _query(db, f"SELECT count(*) FROM {source}")[0][0]
        except sqlite3.OperationalError:
            total = None
        return {**out, "table": table, "columns": columns, "offset": offset, "total": total,
                "rows": [[None if v is None else str(v) for v in row] for row in rows]}


def span(d: dict) -> str:
    """"Rows 201–400 of 1234" for an answer of `read`."""
    if not d["rows"]:
        return "No rows"
    total = "" if d["total"] is None else f" of {d['total']}"
    return f"Rows {d['offset'] + 1}–{d['offset'] + len(d['rows'])}{total}"
