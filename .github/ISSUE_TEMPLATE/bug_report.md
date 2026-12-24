---
name: Bug report
about: Report a crash, site breakage, privacy bypass, or graphics issue
title: "[Bug]: "
labels: bug
---

## Summary
Short description of the problem and expected behavior.

## Environment
- TakeWeb version / commit (`takeweb --version` or `git rev-parse --short HEAD`):
- GNU/Linux distribution and kernel (`uname -r`):
- Desktop environment / window manager:
- Display server (`Wayland`, `XWayland`, or `X11`):
- GPU and driver (`lspci -k | grep -EA3 'VGA|3D'`):
- WebKitGTK, GTK4, and Libadwaita versions:
- Graphics backend override (if any: `auto`, `--wayland`, `--x11`, or `TAKEWEB_*` env vars):

## Steps to Reproduce
1.
2.
3.

## Logs
Run TakeWeb from a terminal with `RUST_LOG=info` (or `RUST_LOG=debug`) and paste relevant output:
```text

```
