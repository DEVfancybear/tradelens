#!/usr/bin/env sh
# Notarizes one file (a zip of the app, or the disk image) with Apple's notary service and waits for
# the result; on anything but "Accepted" it prints Apple's log and fails. Used by the release
# workflow (.github/workflows/release.yml), which sets APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD
# (an app-specific password of that Apple ID). Stapling is the caller's: `xcrun stapler staple`.
set -eu

file="$1"
: "${APPLE_ID:?}" "${APPLE_TEAM_ID:?}" "${APPLE_APP_PASSWORD:?}"

result="$(xcrun notarytool submit "$file" \
    --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" \
    --wait --output-format json)"
echo "$result"
status="$(printf '%s' "$result" | jq -r '.status')"
if [ "$status" != Accepted ]; then
    id="$(printf '%s' "$result" | jq -r '.id')"
    xcrun notarytool log "$id" \
        --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" || true
    echo "::error::notarization of $file: $status" >&2
    exit 1
fi
