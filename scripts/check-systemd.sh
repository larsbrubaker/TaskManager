#!/usr/bin/env bash
# A runtime-only unit with no installation target. Never enable the job.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted &&
   ${RUNNER_OS:-} == Linux && ${GITHUB_EVENT_NAME:-} == push && ${GITHUB_REF:-} == refs/heads/main ]] || exit 1
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
if ! systemctl --user show-environment >/dev/null 2>&1; then
    # A non-login runner sometimes starts without a per-user manager.
    sudo systemctl start "user@$(id -u).service"
fi
systemctl --user show-environment >/dev/null
directory="$XDG_RUNTIME_DIR/systemd/user"
mkdir -p "$directory"
file=$(mktemp "$directory/taskmanager-ci-XXXXXXXX.service")
unit=${file##*/}
cleanup() {
    systemctl --user stop "$unit" || true
    rm -f -- "$file"
    systemctl --user daemon-reload
}
trap cleanup EXIT
cat > "$file" <<EOF
[Unit]
Description=Task Manager disposable user service
[Service]
Type=exec
ExecStart=/usr/bin/sleep 300
EOF
systemctl --user daemon-reload
systemctl --user start "$unit"
export TASKMANAGER_CI_UNIT="${unit%.service}"
export TASKMANAGER_CHECK_SYSTEMD=1
cargo test --offline -p taskmanager-native --bin taskmanager -- \
    system_listing_matches_service_manager_and_is_read_only hosted_user_service_controls --test-threads=1 --nocapture
systemctl --user is-active --quiet "$unit"
