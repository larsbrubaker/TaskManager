#!/bin/sh
# Container entry point. Run a single simulation test on a private bus.
set -eu
test -f /.dockerenv
rpm -q PackageKit tm-preview-base tm-preview-client
mkdir -p /run/dbus
dbus-uuidgen --ensure
dbus-daemon --system --fork
# D-Bus activation waits for both services to answer, even on a cold boot.
dbus-send --system --print-reply --dest=org.freedesktop.PolicyKit1 \
    /org/freedesktop/PolicyKit1/Authority org.freedesktop.DBus.Properties.Get \
    string:org.freedesktop.PolicyKit1.Authority string:BackendName
backend=$(dbus-send --system --print-reply --dest=org.freedesktop.PackageKit \
    /org/freedesktop/PackageKit org.freedesktop.DBus.Properties.Get \
    string:org.freedesktop.PackageKit string:BackendName)
echo "$backend" | grep -F 'string "dnf"'
name=platform::inventory::linux::rpm::kit::tests::packagekit_live_simulation_checks_dependents_without_erasing
/check/platform-tests --list | grep -Fx "$name: test"
TASKMANAGER_CHECK_KIT_LIVE=1 /check/platform-tests --exact "$name" --nocapture
rpm -q tm-preview-base tm-preview-client
