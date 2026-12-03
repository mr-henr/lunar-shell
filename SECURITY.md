# Security policy

Lunar installs a low-level keyboard hook and manages shell windows, so security
reports are taken seriously.

## Reporting a vulnerability

Please do **not** open a public issue. Use GitHub's
[private vulnerability reporting](https://github.com/mr-henr/lunar-shell/security/advisories/new)
for this repository. Include the Windows version, the Lunar version or commit,
and steps to reproduce.

You will get an acknowledgement within 7 days.

## Scope notes

- The keyboard hook only observes the Windows key and whether another key was
  pressed while it was held. It never records or transmits keystrokes.
- Lunar does not use the network.
