# Contributing

Thanks for helping improve Pegboard Lights. Bug reports, ideas and code changes are all welcome.

## Before you start

- **Bugs:** open an [issue](../../issues/new/choose) with the bug report template.
- **Ideas:** open an issue with the feature request template.
- **Security issues:** do not open a public issue. Follow the [security policy](SECURITY.md).
- **Larger changes:** open an issue first, so we can agree on the approach before you spend time on it.

## Development setup

You need Rust 1.95 or newer ([rustup](https://rustup.rs)), git and make.

```bash
git clone https://github.com/henrimuldre/pegboard-lights.git
cd pegboard-lights
cargo test
cargo build --release
```

Only one program can use the dock at a time. Quit an installed Pegboard Lights from the tray before running your build:

```bash
target/release/pegboard-lights             # window (starts the service if needed)
target/release/pegboard-lights --service   # background service only, errors go to the terminal
```

To use the dock without root, install the udev rule once and replug the dock:

```bash
sudo cp packaging/70-nanoleaf-pegboard.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=hidraw
```

## Rules for code changes

- **Tests pass.** `cargo test --locked` must succeed. Add tests for new logic where it can be tested without the dock.
- **Test on the dock.** Changes to device access, the protocol or the lighting engine need a test on a real Pegboard Desk Dock. Mention the firmware version shown in Settings.
- **Keep the brightness limit.** Don't raise the default (400) or remove the limit. Frames above it can make the dock restart.
- **Few dependencies.** Don't add a library without a good reason. Explain new ones in the pull request.
- **Packaging stays in sync.** If you add a file that gets installed, add it to the `.deb` and `.rpm` asset lists in `Cargo.toml`, to `Makefile` (`install` and `uninstall`) and check `packaging/aur/PKGBUILD`.

## Pull requests

- One topic per pull request.
- Describe what changed and why and how you tested it.
- Include screenshots for changes to the window.

By contributing, you agree that your contribution is licensed under the [MIT License](LICENSE).
