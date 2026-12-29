# Packages

`.github/workflows/release.yml` builds everything here. `stage.sh` puts the parts of a package together:

| Part | From |
|---|---|
| `probook` | `cargo build --release` |
| `backend/` | the committed files, without tests |
| `uv` | the official release, version and checksum in `stage.sh` |

Python itself is not included: uv downloads it and the packages from `backend/uv.lock` on the first start, into the
person's data folder. The package is never written to.

## Release

1. Raise `version` in `crates/app/Cargo.toml`, run `cargo check` and commit.
2. `git tag v0.2.0 && git push origin v0.2.0`

The tag has to match the version. Starting the workflow by hand builds and tests the packages without publishing them.

## Signatures

The packages are not signed by a known developer: there is no Apple or Windows certificate. macOS and Windows warn on the
first start.

## Included software

| | License |
|---|---|
| [uv](https://github.com/astral-sh/uv) | MIT or Apache 2.0 |
| [Inter](https://github.com/rsms/inter) | SIL Open Font License 1.1 |
| [Material Symbols](https://github.com/google/material-design-icons) | Apache 2.0 |
| [Lucide](https://github.com/lucide-icons/lucide) | ISC, see `lucide-LICENSE` |
