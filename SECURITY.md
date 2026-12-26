# Security policy

## Supported versions

Only the latest release receives fixes.

| Version | Supported |
|---|---|
| 1.0.2 | Yes |
| 1.0.1 | No |
| 1.0.0 | No |

## Reporting a vulnerability

Please do not report security issues in public issues.

Report them privately through GitHub: open the **Security** tab of this repository and select **Report a vulnerability**.

Include:

- a description of the issue and its impact
- steps to reproduce
- the Pegboard Lights version (`pegboard-lights --version` or the bottom of the Settings dialog)
- your distribution and how you installed the app (`.rpm`, `.deb`, AUR or from source)

You will get an answer as soon as possible. If the report is confirmed, a fix is released and the reporter is credited unless they prefer not to be.

## Scope

In scope:

- the application in `src/` (device access, the background service and its local socket, the settings file)
- the udev rule in `packaging/70-nanoleaf-pegboard.rules`
- the packaging and install scripts (`Makefile`, `packaging/debian/`, the RPM scripts in `Cargo.toml`, `packaging/aur/PKGBUILD`)
- the release workflow and the signing of the `.rpm` packages

Out of scope:

- the dock's firmware and Nanoleaf's own software (report those to Nanoleaf)
- vulnerabilities in third-party libraries, Rust or your distribution's packages (report those to the respective projects)
- packages of Pegboard Lights built or distributed by anyone else

## Security design notes

- The app runs as your normal user and never needs root. It makes no network connections.
- The udev rule gives access to the dock's `hidraw` device (USB ID `37fa:8201`) only to the user logged in (`uaccess`) and to no other device.
- The window and the background service talk through a Unix socket in `$XDG_RUNTIME_DIR`, which only your user can open.
- Settings are stored in `~/.config/pegboard-lights/config.json`. The brightness limit caps the power sent to the LEDs, to keep the dock from restarting (max limit untested for now).
- Release packages are built by GitHub Actions from tagged commits. The `.rpm` packages are signed. The public key is attached to each release as `RPM-GPG-KEY-pegboard-lights` and `SHA256SUMS` lists the checksums of all files.
