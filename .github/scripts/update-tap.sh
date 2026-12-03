#!/usr/bin/env bash
# Points the Homebrew cask (github.com/<owner>/homebrew-tempo) at the new Mac download.
# Usage: update-tap.sh <tag>   (needs TAP_TOKEN and OWNER in the environment, assets/ downloaded)
set -euo pipefail
TAG="$1"
if [ -z "${TAP_TOKEN:-}" ]; then
  echo "::notice::HOMEBREW_TAP_TOKEN isn't set, so the Homebrew tap wasn't updated."
  exit 0
fi
version="${TAG#v}"
dmg=$(find assets/Tempo-macOS -name "Tempo_${version}_universal.dmg" | head -1)
if [ -z "$dmg" ]; then
  echo "::error::No Tempo_${version}_universal.dmg: does the app's version match the tag ${TAG}?"
  exit 1
fi
sha=$(sha256sum "$dmg" | cut -d' ' -f1)
git clone -q "https://x-access-token:${TAP_TOKEN}@github.com/${OWNER}/homebrew-tempo.git" tap
cd tap
sed -i -E "s/^  version \".*\"/  version \"${version}\"/; s/^  sha256 \".*\"/  sha256 \"${sha}\"/" Casks/tempo.rb
grep -E '^  (version|sha256) ' Casks/tempo.rb
if git diff --quiet; then
  echo "The tap is already at ${version}."
  exit 0
fi
git -c user.name="github-actions[bot]" -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
  commit -qam "Tempo ${version}"
git push -q origin HEAD
echo "Homebrew tap updated to ${version}."
