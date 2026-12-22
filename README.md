# Pegboard Lights

An unofficial Linux app for controlling the Nanoleaf Pegboard Desk Dock, with animated scenes, custom colours, brightness controls and system tray integration.

Not affiliated with Nanoleaf.

## Installation

### Fedora, openSUSE, Debian and Ubuntu

Download the package for your system from the [releases page](https://github.com/henrimuldre/pegboard-lights/releases), then install it:

```bash
# Fedora
sudo rpm --import https://github.com/henrimuldre/pegboard-lights/releases/latest/download/RPM-GPG-KEY-pegboard-lights
sudo dnf install ./pegboard-lights-*.rpm

# openSUSE
sudo rpm --import https://github.com/henrimuldre/pegboard-lights/releases/latest/download/RPM-GPG-KEY-pegboard-lights
sudo zypper install ./pegboard-lights-*.rpm

# Debian / Ubuntu
sudo apt install ./pegboard-lights_*.deb
```

### Arch Linux

Available in the AUR:

```bash
yay -S pegboard-lights
```

### From source

Requires Rust 1.95 or newer ([rustup](https://rustup.rs) if your distribution's version is older).

```bash
git clone https://github.com/henrimuldre/pegboard-lights.git
cd pegboard-lights
make && sudo make install
```

Unplug and reconnect the dock after installation.

## Notes

- Lighting animations continue running in the background when the app window is closed.
- The background service can be stopped from the system tray.
- Pressing the physical button on the dock restores its built-in lighting mode.
- GNOME requires the AppIndicator extension to display the system tray icon.

## Thanks

Thanks to [crescentrose](https://github.com/crescentrose) for the article
[Writing a basic Linux device driver when you know nothing about Linux drivers or USB](https://crescentro.se/posts/writing-drivers/),
which explains how the dock talks over USB.

## License

MIT