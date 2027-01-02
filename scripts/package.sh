#!/bin/sh
# Builds this system's release packages into dist/. Needs `rune` (rune-cli at the pinned revision)
# and THIRD_PARTY_LICENSES.txt (scripts/notices.sh). Linux also needs APPIMAGETOOL_REAL and
# APPIMAGE_RUNTIME_FILE. With MOCKAW_UPDATE_PUBLIC_KEY set, the app can update itself, and macOS
# and Windows need `rune-update-pack` for what it updates from. Publishes nothing.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
out=target/package
rm -rf dist "$out"
mkdir -p dist "$out"

# What the installed app of this system updates itself from: update_payload DIR NAME TARGET [ROOT]
update_payload() {
    [ -n "${MOCKAW_UPDATE_PUBLIC_KEY:-}" ] || return 0
    rune-update-pack --app-dir "$1" --out "dist/Mockaw-$version-$2.tar.zst" --target "$3" \
        --receipt "$out/update.bundle.json" ${4:+--root-prefix "$4"}
}

# Puts the `mockaw` command and the notices into one folder, ready to be packed.
cli_folder() {
    mkdir "$out/$1"
    cp "$2" LICENSE THIRD_PARTY_NOTICES.md THIRD_PARTY_LICENSES.txt "$out/$1/"
}

case "$(uname -s)" in
Darwin)
    export MACOSX_DEPLOYMENT_TARGET=13.0
    rune bundle --out-dir "$out" --format app --icon packaging/icons/mockaw.icns \
        --category public.app-category.developer-tools --file-type json:application/json::Editor
    app="$out/Mockaw.app"
    # Offer the app under "Open With" and never make it the app that opens .json files.
    /usr/libexec/PlistBuddy \
        -c 'Add :CFBundleDocumentTypes:0:LSHandlerRank string Alternate' \
        -c 'Add :CFBundleDocumentTypes:0:LSItemContentTypes array' \
        -c 'Add :CFBundleDocumentTypes:0:LSItemContentTypes:0 string public.json' \
        "$app/Contents/Info.plist"
    # The Homebrew cask links this `mockaw`, so its place must stay.
    cargo build --release --locked -p mockaw-cli
    mkdir "$app/Contents/Helpers"
    cp target/release/mockaw "$app/Contents/Helpers/"
    # The ad-hoc signature Apple Silicon needs. It covers Info.plist, so it comes last.
    codesign --force --deep --sign - "$app"
    mkdir -p "$out/dmg/.background"
    cp -R "$app" "$out/dmg/"
    ln -s /Applications "$out/dmg/Applications"
    # The window Finder opens (docs/dmg-window.md). Its layout finds the picture by the volume and
    # file names, on HFS+.
    cp packaging/dmg/background.jpg "$out/dmg/.background/"
    cp packaging/dmg/DS_Store "$out/dmg/.DS_Store"
    hdiutil create -quiet -volname Mockaw -fs HFS+ -srcfolder "$out/dmg" -format ULMO \
        "dist/Mockaw-$version-macos-arm64.dmg"
    update_payload "$app" macos-arm64 aarch64-apple-darwin Mockaw.app

    name="mockaw-cli-$version-macos-arm64"
    cli_folder "$name" target/release/mockaw
    tar -czf "dist/$name.tar.gz" -C "$out" "$name"
    ;;
Linux)
    export APPIMAGE_EXTRACT_AND_RUN=1
    rune bundle --out-dir "$out" --format deb,appimage --category Development \
        --appimagetool "$PWD/scripts/appimagetool.sh"
    # rune bundle names no file argument in the desktop entry unless it also claims a file type,
    # which on Linux could make the app the default for .json. `%F` lets "Open With" pass a file.
    dpkg-deb --raw-extract "$out"/*.deb "$out/deb"
    # The `mockaw` command, which `rune bundle` does not put in.
    cargo build --release --locked -p mockaw-cli
    install -m 0755 target/release/mockaw "$out/deb/usr/bin/mockaw"
    sed -i 's/^Exec=mockaw-desktop$/Exec=mockaw-desktop %F/' "$out"/deb/usr/share/applications/*.desktop
    sed -i 's/^Maintainer: .*/Maintainer: itsmeyaw <itsmeyaw@users.noreply.github.com>/' \
        "$out/deb/DEBIAN/control"
    # As `rune bundle` counts it: every installed byte, in KiB.
    size=$(find "$out/deb" -type f ! -path "$out/deb/DEBIAN/*" -printf '%s\n' |
        awk '{ bytes += $1 } END { print int((bytes + 1023) / 1024) }')
    sed -i "s/^Installed-Size: .*/Installed-Size: $size/" "$out/deb/DEBIAN/control"
    dpkg-deb --root-owner-group -Zxz --build "$out/deb" "dist/mockaw-desktop_${version}_amd64.deb"
    cp "$out"/*.AppImage "dist/Mockaw-$version-linux-x86_64.AppImage"
    ;;
*)
    # No Visual C++ Redistributable needed.
    export RUSTFLAGS='-C target-feature=+crt-static'
    rune bundle --out-dir "$out" --format win-dir,win-zip
    cp "$out"/*.zip "dist/Mockaw-$version-windows-x64.zip"
    # The setup file and the update hold the `mockaw` command in `bin`. The portable .zip, packed
    # above, does not.
    cargo build --release --locked -p mockaw-cli
    app=$(echo "$out"/*-windows-*/)
    mkdir "$app/bin"
    cp target/release/mockaw.exe "$app/bin/"
    update_payload "$app" windows-x64 x86_64-pc-windows-msvc
    # `rune bundle` puts the binary it is given in front of the packed app, and packs that same
    # binary as the app. Give it the small installer, and the app as a resource under the same
    # name, which replaces the installer in the packed files.
    cargo build --release --locked -p mockaw-desktop --bin mockaw-setup
    rune bundle --out-dir "$out/setup" --format win-setup --file-type json:application/json \
        --bin-path target/release/mockaw-setup.exe \
        --resource target/release/mockaw-desktop.exe:mockaw-desktop.exe \
        --resource target/release/mockaw.exe:bin/mockaw.exe
    cp "$out"/setup/*-setup.exe "dist/Mockaw-$version-windows-x64-setup.exe"

    name="mockaw-cli-$version-windows-x64"
    cli_folder "$name" target/release/mockaw.exe
    (cd "$out" && 7z a -tzip -bso0 "../../dist/$name.zip" "$name")
    ;;
esac
ls -l dist
