#!/usr/bin/env bash
# Writes latest.json, the file Tempo's in-app updater reads from the newest release:
#   bash .github/scripts/latest-json.sh <tag> <folder with the built files> <out file>
# Every installer that has a .sig beside it (signed by CI with TAURI_SIGNING_PRIVATE_KEY) gets an
# entry for the kind of install it updates. Without signatures nothing is written, and the step
# says so: then that release can't be installed from inside Tempo.
set -euo pipefail
tag="$1"; dir="$2"; out="$3"
version="${tag#v}"
base="https://github.com/${GITHUB_REPOSITORY:-BenLite0/tempo-player}/releases/download/${tag}"

platforms='{}'
add() { # key file
  local key="$1" file="$2"
  platforms=$(jq --arg k "$key" --arg url "$base/$(basename "$file")" --rawfile sig "$file.sig" \
    '. + {($k): {url: $url, signature: ($sig | rtrimstr("\n"))}}' <<<"$platforms")
}
while IFS= read -r -d '' sig; do
  f="${sig%.sig}"
  [ -f "$f" ] || continue
  case "$f" in
    *-setup.exe)    add windows-x86_64-nsis "$f"; add windows-x86_64 "$f" ;;
    *.msi)          add windows-x86_64-msi "$f" ;;
    *_portable.zip) add windows-x86_64-portable "$f" ;;
    *.app.tar.gz)   for a in aarch64 x86_64; do add "darwin-$a-app" "$f"; add "darwin-$a" "$f"; done ;;
    *.AppImage)     add linux-x86_64-appimage "$f"; add linux-x86_64 "$f" ;;
    *.deb)          add linux-x86_64-deb "$f" ;;
    *.rpm)          add linux-x86_64-rpm "$f" ;;
  esac
done < <(find "$dir" -name '*.sig' -print0 | sort -z)

if [ "$(jq 'length' <<<"$platforms")" = 0 ]; then
  echo "::warning::No signed installers (is the TAURI_SIGNING_PRIVATE_KEY secret set?). This release won't be offered as an in-app update."
  exit 0
fi

# The "What's new" bullets from RELEASE_NOTES.md, shown in Tempo's update card.
notes=$(awk '/^## What.s new/{on=1; next} on && (/^## / || /^Earlier updates/){exit} on' RELEASE_NOTES.md | sed -e '/./,$!d')
jq -n --arg v "$version" --arg notes "$notes" --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --argjson p "$platforms" \
  '{version: $v, notes: $notes, pub_date: $date, platforms: $p}' > "$out"
echo "Wrote $out for $(jq -r '.platforms | keys | join(", ")' "$out")"
