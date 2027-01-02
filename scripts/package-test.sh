#!/bin/sh
# Installs or opens the packages in dist/ on this machine as a user would, and checks that the app
# starts a Mock Server. Writes idle memory to the job summary. For CI and throwaway machines: it
# installs the .deb. Windows has scripts/package-test.ps1.
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
summary=${GITHUB_STEP_SUMMARY:-/dev/null}
IDLE_SECONDS=40
MEMORY_LIMIT_MB=100

fail() {
    echo "package test failed: $1" >&2
    exit 1
}

# A copy, as the app writes to the files it opens.
environment() {
    cp packaging/smoke.json "$tmp/$1.json"
    echo "$tmp/$1.json"
}

# Waits until the Mock Server of the app answers.
served() {
    for _ in $(seq 60); do
        if [ "$(curl -s http://127.0.0.1:3917/hello)" = "hello from the package" ]; then
            return 0
        fi
        sleep 1
    done
    fail "no answer from the Mock Server ($1)"
}

gone() {
    for _ in $(seq 30); do
        pgrep -f "$1" >/dev/null || return 0
        sleep 1
    done
    fail "$1 did not end"
}

memory() {
    echo "### Idle memory, $1, one Mock Server running: $2 MB (limit $MEMORY_LIMIT_MB MB)" |
        tee -a "$summary"
}

# A `mockaw` command out of its archive.
cli() {
    mkdir "$tmp/cli"
    tar -xzf dist/mockaw-cli-*"$1".tar.gz -C "$tmp/cli" --strip-components 1
    test -f "$tmp/cli/THIRD_PARTY_LICENSES.txt" || fail "no notices in the CLI archive"
    "$tmp/cli/mockaw" --version
    "$tmp/cli/mockaw" validate --data packaging/smoke.json
}

case "$(uname -s)" in
Darwin)
    hdiutil attach -quiet -nobrowse -mountpoint "$tmp/dmg" dist/*.dmg
    app="$tmp/dmg/Mockaw.app"
    codesign --verify --deep --strict --verbose=2 "$app"
    codesign --display --verbose=2 "$app" 2>&1 | grep -q 'Signature=adhoc' || fail "not ad-hoc signed"
    for notice in LICENSE THIRD_PARTY_NOTICES.md THIRD_PARTY_LICENSES.txt; do
        test -f "$app/Contents/Resources/$notice" || fail "no $notice in the app"
    done
    # Through a link, as "Install the mockaw Command…" makes one.
    ln -s "$app/Contents/Helpers/mockaw" "$tmp/mockaw"
    "$tmp/mockaw" validate --data packaging/smoke.json || fail "no command in the app"
    rank=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleDocumentTypes:0:LSHandlerRank' "$app/Contents/Info.plist")
    test "$rank" = Alternate || fail "the app claims .json as $rank"
    cmp -s packaging/dmg/DS_Store "$tmp/dmg/.DS_Store" || fail "no window layout in the disk image"
    cmp -s packaging/dmg/background.jpg "$tmp/dmg/.background/background.jpg" ||
        fail "no window picture in the disk image"
    open -n "$app" --args "$(environment dmg)" --start
    served dmg
    sleep "$IDLE_SECONDS"
    pid=$(pgrep -x mockaw-desktop) || fail "the app did not stay up"
    served "dmg, after waiting"
    footprint=$(sudo footprint "$pid" | sed -n 's/.*Footprint: \([0-9.]*\) \([KMG]\)B.*/\1 \2/p' | head -n 1)
    kill "$pid"
    gone mockaw-desktop
    hdiutil detach -quiet "$tmp/dmg"
    mb=$(echo "$footprint" | awk '{ print $1 * ($2 == "G" ? 1024 : $2 == "K" ? 1 / 1024 : 1) }')
    memory macOS "$mb"
    awk -v mb="$mb" -v limit="$MEMORY_LIMIT_MB" 'BEGIN { exit !(mb > 0 && mb <= limit) }' ||
        fail "idle memory"
    cli macos-arm64
    codesign --verify "$tmp/cli/mockaw"
    ;;
Linux)
    # The .deb in a clean system, with nothing it does not ask for but the display server of the
    # test. The app draws with the CPU on Linux, so it needs no graphics driver.
    docker run --rm -v "$PWD/dist:/dist:ro" -v "$PWD/packaging:/packaging:ro" \
        -v "$PWD/scripts:/scripts:ro" \
        ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09 \
        /scripts/deb-test.sh

    sudo apt-get update -qq
    sudo apt-get install -y -qq ./dist/*.deb xvfb >/dev/null
    Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
    xvfb=$!
    export DISPLAY=:99
    sleep 2

    appimage=$(echo dist/*.AppImage)
    (cd "$tmp" && "$OLDPWD/$appimage" --appimage-extract 'usr/share/mockaw-desktop/*' >/dev/null)
    test -s "$tmp/squashfs-root/usr/share/mockaw-desktop/appimage-runtime-licenses.txt" ||
        fail "no runtime licences in the AppImage"
    "$appimage" "$(environment appimage)" --start &
    app=$!
    served AppImage
    kill "$app"
    gone 'appimage.json'

    mockaw-desktop "$(environment deb)" --start &
    app=$!
    served deb
    sleep "$IDLE_SECONDS"
    kill -0 "$app" || fail "the app did not stay up"
    mb=$(awk '/^Pss:/ { printf "%.1f", $2 / 1000 }' "/proc/$app/smaps_rollup")
    kill "$app"
    kill "$xvfb"
    memory Linux "$mb"
    awk -v mb="$mb" -v limit="$MEMORY_LIMIT_MB" 'BEGIN { exit !(mb > 0 && mb <= limit) }' ||
        fail "idle memory"
    ;;
*)
    fail "no test for this system"
    ;;
esac
echo "package test passed"
