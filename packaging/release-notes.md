| System | File |
|---|---|
| Windows 10 and 11 | `.msi` (installer) or `portable.zip` (unpack and start `probook.exe`) |
| macOS 11 or newer, Apple silicon and Intel | `.dmg` |
| Debian 12, Ubuntu 22.04 or newer | `.deb` |
| Fedora, openSUSE | `.rpm` |
| Other Linux systems with glibc 2.35 or newer | `.AppImage` |

You need Git. On the first start ProBook downloads Python and its packages, so be online once; this takes a moment.

**The packages are not signed by a known developer.**
- macOS blocks the first start: open *System Settings → Privacy & Security* and choose **Open Anyway**.
- Windows shows “Windows protected your PC”: choose **More info → Run anyway**.

`SHA256SUMS` contains the checksums.
