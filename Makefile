# Build and install Pegboard Lights from source.
#
#   make                  build (as your normal user)
#   sudo make install     install to /usr/local and reload udev rules
#   sudo make uninstall
#
# Packagers: make install DESTDIR="$pkgdir" PREFIX=/usr

PREFIX  ?= /usr/local
BINDIR  ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
# udev only reads rules from /usr/lib and /etc, donät use /usr/local
UDEVDIR ?= $(if $(filter /usr,$(PREFIX)),/usr/lib/udev/rules.d,/etc/udev/rules.d)
CARGO   ?= cargo

APP   = pegboard-lights
BIN   = target/release/$(APP)
RULES = 70-nanoleaf-pegboard.rules

.PHONY: all build test install uninstall clean

all: build

build:
	$(CARGO) build --release --locked

test:
	$(CARGO) test --locked

# Doesn't build, so `sudo make install` never runs cargo as root.
install:
	@test -x $(BIN) || { echo "Run 'make' first (as your normal user)."; exit 1; }
	install -Dm755 $(BIN) $(DESTDIR)$(BINDIR)/$(APP)
	install -Dm644 packaging/$(APP).desktop $(DESTDIR)$(DATADIR)/applications/$(APP).desktop
	install -Dm644 assets/$(APP).svg $(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/$(APP).svg
	install -Dm644 packaging/$(RULES) $(DESTDIR)$(UDEVDIR)/$(RULES)
	install -Dm644 LICENSE $(DESTDIR)$(DATADIR)/licenses/$(APP)/LICENSE
	@if [ -z "$(DESTDIR)" ] && command -v udevadm >/dev/null; then \
		udevadm control --reload && udevadm trigger --subsystem-match=hidraw; \
		echo "Installed. Replug the dock if Pegboard Lights can't open it."; \
	fi

uninstall:
	rm -f $(DESTDIR)$(BINDIR)/$(APP) \
	      $(DESTDIR)$(DATADIR)/applications/$(APP).desktop \
	      $(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/$(APP).svg \
	      $(DESTDIR)$(UDEVDIR)/$(RULES)
	rm -rf $(DESTDIR)$(DATADIR)/licenses/$(APP)
	@if [ -z "$(DESTDIR)" ] && command -v udevadm >/dev/null; then udevadm control --reload; fi

clean:
	$(CARGO) clean
