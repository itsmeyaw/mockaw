#!/bin/sh
# Run by scripts/package-test.sh inside a clean container: install the .deb and start a Mock Server.
set -eu
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends /dist/*.deb >/dev/null
test -f /usr/share/mockaw-desktop/THIRD_PARTY_LICENSES.txt
mockaw --version
grep -qx 'Exec=mockaw-desktop %F' /usr/share/applications/id.itsmeyaw.mockaw.desktop
if grep -q '^MimeType=' /usr/share/applications/id.itsmeyaw.mockaw.desktop; then exit 1; fi
apt-get install -y -qq --no-install-recommends xvfb xauth curl >/dev/null
cp /packaging/smoke.json /tmp/environment.json
xvfb-run -a mockaw-desktop /tmp/environment.json --start &
app=$!
for _ in $(seq 60); do
    if [ "$(curl -s http://127.0.0.1:3917/hello)" = "hello from the package" ]; then
        # Still up a moment later, so it did not fail right after starting the server.
        sleep 5
        kill -0 "$app"
        apt-get remove -y -qq mockaw-desktop >/dev/null
        test ! -e /usr/bin/mockaw
        echo "the .deb runs in a clean system"
        exit 0
    fi
    sleep 1
done
echo "no answer from the Mock Server of the installed .deb" >&2
exit 1
