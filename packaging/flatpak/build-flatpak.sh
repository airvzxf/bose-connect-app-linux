#!/usr/bin/env bash
# Build the Flatpak bundle of the window:
#   target/flatpak/bose-connect-gui-<version>-<arch>.flatpak
set -euo pipefail
cd "$(dirname "$0")/../.."

id=io.github.airvzxf.bose-connect-app-linux
out=target/flatpak
flathub=https://dl.flathub.org/repo/flathub.flatpakrepo
version="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)"
bundle="$out/bose-connect-gui-$version-$(flatpak --default-arch).flatpak"

builder=(flatpak-builder)
if ! command -v flatpak-builder >/dev/null; then
    builder=(flatpak run org.flatpak.Builder)
fi

mkdir -p "$out"
rm -rf "$out/repo"
flatpak remote-add --user --if-not-exists flathub "$flathub"
# Flathub sometimes answers 503 for a static delta (a prepacked download).
# Without deltas it is slower, but it installs the same commit.
install() {
    local flags=(--user -y --noninteractive --or-update)
    flatpak install "${flags[@]}" flathub "$1" && return
    echo "::warning::$1: download failed, retrying without static deltas"
    flatpak install "${flags[@]}" --no-static-deltas flathub "$1"
}
runtime="$(sed -n "s/^runtime-version: *'\(.*\)'/\1/p" "packaging/flatpak/$id.yml")"
install "org.gnome.Platform//$runtime"
install "org.gnome.Sdk//$runtime"
# The SDK names the branch of its extensions.
branch="$(flatpak info --user --show-metadata "org.gnome.Sdk//$runtime" |
    sed -n '/^\[Extension org.freedesktop.Sdk.Extension\]/,/^\[/s/^version *= *//p')"
install "org.freedesktop.Sdk.Extension.rust-stable//$branch"
"${builder[@]}" --user --force-clean --install-deps-from=flathub \
    --state-dir="$out/state" --repo="$out/repo" \
    "$out/build" "packaging/flatpak/$id.yml"
# The bundle names Flathub, so installing it also finds the runtime.
flatpak build-bundle --runtime-repo="$flathub" "$out/repo" "$bundle" "$id"
echo "$bundle"
