#!/bin/bash
# Check the actual executable, including strings from statically linked
# dependencies. Do not print a matching path or any other binary contents.
set -eu
export LC_ALL=C
for binary in "$@"; do
    if [ ! -s "$binary" ]; then
        echo "error: missing or empty executable: ${binary##*/}" >&2
        exit 1
    fi
    if grep -aFq -e "/Users/" -e "$HOME/" "$binary"; then
        echo "error: ${binary##*/} contains a user directory. Rebuild before distributing." >&2
        exit 1
    else
        # A read error must also stop the release.
        result=$?
        [ "$result" = 1 ] || exit "$result"
    fi
done
