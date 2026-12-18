#!/usr/bin/env bash
# Publish a release: bump the version, build the signed phone APK, commit,
# tag, push, and upload the APK to GitHub Releases. Phones running timlo see
# the new version (Settings → About, or the banner) and install it in-app.
#
#   scripts/release.sh 0.2.0
#
# Needs: a clean tree on master, `gh` logged in, and the signing key
# (app/src-tauri/gen/android/keystore.properties → ~/.config/timlo/android-release.jks).
# Back that key up: an APK signed with another key can't update the app.
set -euo pipefail

die() { echo "release: $*" >&2; exit 1; }

version=${1:-}
version=${version#v}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: scripts/release.sh X.Y.Z"
tag="v$version"

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

[[ $(git branch --show-current) == master ]] || die "switch to master first"
git diff --quiet && git diff --cached --quiet || die "commit or stash your changes first"
[[ -z $(git ls-files --others --exclude-standard) ]] || die "untracked files present; commit or remove them first"
git rev-parse -q --verify "refs/tags/$tag" >/dev/null && die "$tag already exists"
gh auth status >/dev/null 2>&1 || die "gh isn't logged in (run: gh auth login)"
[[ -f app/src-tauri/gen/android/keystore.properties ]] || die "no signing key (app/src-tauri/gen/android/keystore.properties)"

git fetch -q origin master
[[ $(git rev-list --count HEAD..origin/master) == 0 ]] || die "origin/master has commits you don't; pull first"

current=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
newest=$(printf '%s\n%s\n' "$current" "$version" | sort -V | tail -1)
[[ $version != "$current" && $newest == "$version" ]] || die "$version must be newer than $current"
prev_tag=$(git describe --tags --abbrev=0 2>/dev/null || true)

restore() { echo "release: failed; undoing the version bump" >&2; git checkout -- Cargo.toml Cargo.lock app/src-tauri/tauri.conf.json app/package.json app/package-lock.json; }
trap restore ERR

echo "== $current → $version"
sed -i "0,/^version = \".*\"/s//version = \"$version\"/" Cargo.toml
sed -i "0,/\"version\": \"[^\"]*\"/s//\"version\": \"$version\"/" app/src-tauri/tauri.conf.json
(cd app && npm version "$version" --no-git-tag-version --allow-same-version >/dev/null)
cargo update --workspace --offline -q 2>/dev/null || cargo update --workspace -q

echo "== building the signed APK (a few minutes)"
log=$(mktemp)
(cd app && . ../scripts/android-env.sh && npx tauri android build --apk --target aarch64) >"$log" 2>&1 || {
  grep -E 'error|Error|e: ' "$log" | head -20; die "build failed (full log: $log)"; }
apk=app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
[[ -f $apk ]] || die "no APK at $apk"
. scripts/android-env.sh
apksigner=$(ls -d "$ANDROID_HOME"/build-tools/*/apksigner | sort -V | tail -1)
"$apksigner" verify "$apk" || die "the APK isn't signed"
out="target/timlo-$version.apk"
cp "$apk" "$out"

trap - ERR
echo "== commit, tag and push $tag"
git add Cargo.toml Cargo.lock app/src-tauri/tauri.conf.json app/package.json app/package-lock.json
git commit -q -m "Release $tag"
git tag -a "$tag" -m "timlo $version"
git push -q origin master "$tag"

notes=$(git log --pretty='- %s' ${prev_tag:+"$prev_tag"..}HEAD~1 | head -40)
gh release create "$tag" "$out" --title "timlo $version" --notes "${notes:-First release.}"
echo "== released $tag: phones will offer the update"
