#!/usr/bin/env bash
# Run the native Linux test against a disposable Fedora PackageKit service.
set -euo pipefail
dir=$(cd "$(dirname "$0")" && pwd)
if [[ $# == 0 ]]; then
    cd "$dir/.."
    binary=$(cargo test --no-run -p taskmanager-native --bin taskmanager --message-format=json |
        python3 -c 'import json, sys
for line in sys.stdin:
    obj = json.loads(line)
    if obj.get("executable") and obj["profile"]["test"] and obj["target"]["name"] == "taskmanager":
        print(obj["executable"])')
else
    binary=$1
fi
test -x "$binary"
binary=$(realpath "$binary")
image=$(docker build --quiet --file "$dir/packagekit/Containerfile" "$dir/packagekit")
docker run --rm --network none \
    --mount "type=bind,src=$binary,dst=/check/platform-tests,readonly" "$image"
