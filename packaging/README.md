# Packaging

The GUI needs GTK 4.22, libadwaita 1.9 and GLib 2.88 or newer. Arch
Linux (and CachyOS, Manjaro), Ubuntu 26.04 and Fedora 44 and 45 ship
them; Debian 13 does not.

The Debian package and the Arch package `audiovek-gui` install:

* the window: `/usr/bin/audiovek-gui`
* the command line tool: `/usr/bin/audiovek` (Debian
  only; on Arch it is the `audiovek-cli` package)
* launcher entry:
  `/usr/share/applications/io.github.airvzxf.audiovek.desktop`
* AppStream metadata:
  `/usr/share/metainfo/io.github.airvzxf.audiovek.metainfo.xml`
* the icon:
  `/usr/share/icons/hicolor/scalable/apps/io.github.airvzxf.audiovek.svg`
* the symbolic icon:
  `/usr/share/icons/hicolor/symbolic/apps/io.github.airvzxf.audiovek-symbolic.svg`
* tab completion for the window:
  `/usr/share/bash-completion/completions/audiovek-gui`

The C library (`libaudiovek.so`, `audiovek.h`) stays a
release asset for developers; the packages do not install it.

The desktop file, the metainfo and the icons live in `linux/`. The
names matter: the window's application id and its notifications use
`io.github.airvzxf.audiovek`, and KDE Plasma finds the
notification's icon and name only through a desktop file of that
name.

## Arch Linux (`aur/`)

Two recipes, one per AUR package; both build the release tarball of
the tag `v<pkgver>`:

* `aur/audiovek-gui/PKGBUILD`: the window. It does not use the
  command line tool and does not depend on it.
* `aur/audiovek-cli/PKGBUILD`: the command line tool alone,
  `/usr/bin/audiovek`. It needs neither GTK nor
  libadwaita.

From the recipe's folder:

```bash
makepkg -si
```

The release PR sets `pkgver` and `sha256sums=('SKIP')`, because the
tarball exists only after the tag. Once the tag is pushed, run
`updpkgsums` and `makepkg --printsrcinfo > .SRCINFO` in each folder
and commit the result before the AUR upload.

## Debian and Ubuntu (`cargo deb`)

The configuration is the `[package.metadata.deb]` table of
`crates/audiovek-gui/Cargo.toml`. Build it with:

```bash
packaging/debian/build-deb.sh
# → target/debian/audiovek_<version>-1_amd64.deb
sudo apt install ./target/debian/audiovek_*.deb
```

The script installs the pinned `cargo-deb` if needed, builds both
binaries and packs them. CI builds the package on every pull request
(job `deb`), and the release workflow attaches it to the GitHub
Release.

Build it on the oldest release it should install on (Ubuntu 26.04):
`$auto` takes the library versions from the build system.

## Fedora (`rpm/`)

One spec, `rpm/audiovek.spec`, builds the release tarball of the
tag `v<Version>` into two packages, split like the AUR ones:

* `audiovek-gui`: the window, with the files listed above.
* `audiovek-cli`: the command line tool alone.

Fedora 44 is the first release with the GTK and libadwaita the window
needs. Cargo downloads the crates while building, so the build needs
network access. Build it in a Fedora 44 container:

```bash
podman run --rm -it -v "$PWD/packaging/rpm:/work:Z" \
    registry.fedoraproject.org/fedora:44 bash
dnf -y install rpm-build rpmdevtools dnf-plugins-core
cd /work && rpmdev-setuptree
spectool -g -R audiovek.spec
dnf -y builddep audiovek.spec
rpmbuild -ba audiovek.spec
# → ~/rpmbuild/RPMS/x86_64/audiovek-{gui,cli}-<version>-1.fc44.x86_64.rpm
```

The COPR project is `airvzxf/audiovek`, with the `fedora-44` and
`fedora-45` chroots for `x86_64` and `aarch64`. It needs "Enable
internet access during builds", and a new build takes the raw URL of
the spec on `main`, which COPR downloads together with the tarball it
names:

```bash
copr-cli build audiovek \
    https://raw.githubusercontent.com/airvzxf/audiovek/main/packaging/rpm/audiovek.spec
```

On each release, set `Version`, reset `Release` to 1 and add a
`%changelog` entry.

## Flatpak (`flatpak/`)

`flatpak/io.github.airvzxf.audiovek.yml` builds the
window from this checkout on the GNOME 51 runtime, so it also runs on
distributions without GTK 4.22. Cargo downloads the crates while
building. Build the bundle with:

```bash
packaging/flatpak/build-flatpak.sh
# → target/flatpak/audiovek-gui-<version>-x86_64.flatpak
flatpak install --user ./target/flatpak/audiovek-gui-*.flatpak
```

The script needs `flatpak` and `flatpak-builder` (or the Flatpak
`org.flatpak.Builder`). CI builds and installs the bundle on every pull
request (job `flatpak`), and the release workflow attaches it to the
GitHub Release. It is not on Flathub.

The sandbox cannot see `mpris-proxy` or restart WirePlumber, so the
window hides the `mpris-proxy` notice and the button that sets
44.1 kHz.

## Check the metadata

```bash
appstreamcli validate --no-net \
    packaging/linux/metainfo/io.github.airvzxf.audiovek.metainfo.xml
desktop-file-validate packaging/linux/desktop/audiovek-gui.desktop
```
