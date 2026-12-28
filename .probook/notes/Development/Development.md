# Development

How ProBook works inside and how you change it. If you only want to use it, read the [[Guide]].

## Reading order

1. [[Architecture]]: the parts and how they work together
2. [[Protocol]]: how window and backend talk
3. [[Notebook and files]]: what is where on disk
4. [[Resolving citations]]: from text to code

## Single topics

| Topic | Page |
|---|---|
| People and agents in the same note | [[Concurrent writing]] |
| Starting and stopping code | [[Execution]] |
| “Cited in …” in the source code | [[Code comments]] |
| egui, tabs, themes | [[Window]] |
| LSP | [[Language servers]] |
| Textual, tiles, Neovim | [[Terminal interface internals]] |
| CLI, MCP and skill | [[Agent interfaces]] |

## Contributing

- [[Extending]]: a new command, language, theme or plugin
- [[Tests and CI]]
- [[Decisions]]: why it is the way it is

> [!tip] How these docs stay right
> Before a change, `probook refs FILE::Symbol` shows which pages describe the place. Afterwards, `probook check` shows which ones you have to compare. Once the text is right again, run `probook review PAGE`.

## Get going

```text
cargo run -- .                          window with this notebook
cargo run -- cli                        terminal interface
uv run --project backend pytest backend
```
