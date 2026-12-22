#!/bin/bash
# Sends a zip or dmg to Apple's notary service and waits. Fails, with Apple's log, unless it's accepted.
set -euo pipefail
key=(--key "${NOTARY_KEY:?}" --key-id "${NOTARY_KEY_ID:?}" --issuer "${NOTARY_ISSUER:?}")
out=$(xcrun notarytool submit "$1" "${key[@]}" --wait --timeout 30m --output-format json)
id=$(plutil -extract id raw - <<< "$out")
status=$(plutil -extract status raw - <<< "$out")
echo "$1: $status ($id)"
[ "$status" = Accepted ] || { xcrun notarytool log "$id" "${key[@]}"; exit 1; }
