#!/usr/bin/env bash
# Packs a released Windows x64 Filewinch into an UNSIGNED .msix for the Microsoft Store, on macOS
# or Linux. The Store signs the package itself, so nothing here signs it.
#   dist/windows/msix/Filewinch-<version>-x64.msix
#
# Usage (from anywhere in the repo):
#   scripts/package-msix.sh --identity-name 12345XploreDatum.Filewinch \
#     --publisher "CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX" \
#     --publisher-display-name "XploreDatum Technologies LLP" --version 0.9.0
#   IDENTITY_NAME=... PUBLISHER="CN=..." PUBLISHER_DISPLAY_NAME=... VERSION=0.9.0 scripts/package-msix.sh
#   --input DIR   the release zip's unzipped Filewinch\ folder (default: dist/windows/msix/input/Filewinch)
# Flags win over environment variables. The identity values are in Partner Center under the app's
# Product identity (Package/Identity/Name, Package/Identity/Publisher, PublisherDisplayName).
# VERSION is x.y.z (or x.y.z.0); the package gets x.y.z.0, as the Store reserves the fourth part.
#
# To get the input:
#   gh release download v0.9.0 -R XploreDatum/filewinch -p '*windows-x64.zip' -D dist/windows/msix/input/
#   (cd dist/windows/msix/input && unzip -o Filewinch-0.9.0-windows-x64.zip)
#
# Each run stages into a fresh dist/windows/msix/build/<n>/layout/ (older runs are left alone).
# The package holds Filewinch.exe, filewinch.ico, LICENSE and README.md from the input,
# packaging/windows/msix/Assets/ and the manifest filled in from AppxManifest.xml.in. The zip's
# Install-StartMenuShortcut.ps1 is left out: MSIX installs its own Start entry.
#
# Needs makemsix, from Microsoft's msix-packaging SDK built with pack support
# (https://github.com/microsoft/msix-packaging: `./makemac.sh --pack` or the same cmake flags).
# Found as $MAKEMSIX, then on PATH, then ../tools/msix-packaging/build-pack/bin/makemsix beside
# the repo. makemsix pack also checks the manifest against Microsoft's AppxManifest schemas.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(pwd)
shopt -u patsub_replacement 2>/dev/null || true   # bash 5.2+: '&' in ${x//a/b} stays literal

die() { echo "package-msix.sh: $*" >&2; exit 1; }

identity_name=${IDENTITY_NAME:-}
publisher=${PUBLISHER:-}
publisher_display_name=${PUBLISHER_DISPLAY_NAME:-}
version=${VERSION:-}
input="$root/dist/windows/msix/input/Filewinch"
while [ $# -gt 0 ]; do
  case "$1" in
    --identity-name|--publisher|--publisher-display-name|--version|--input)
      [ $# -ge 2 ] || die "$1 needs a value"
      case "$1" in
        --identity-name) identity_name=$2 ;;
        --publisher) publisher=$2 ;;
        --publisher-display-name) publisher_display_name=$2 ;;
        --version) version=$2 ;;
        --input) input=$2 ;;
      esac
      shift 2 ;;
    -h|--help) sed -n '2,29p' "$0"; exit 0 ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
done

missing=()
[ -n "$identity_name" ] || missing+=("IDENTITY_NAME (--identity-name)")
[ -n "$publisher" ] || missing+=("PUBLISHER (--publisher)")
[ -n "$publisher_display_name" ] || missing+=("PUBLISHER_DISPLAY_NAME (--publisher-display-name)")
[ -n "$version" ] || missing+=("VERSION (--version)")
if [ ${#missing[@]} -gt 0 ]; then
  printf 'package-msix.sh: missing %s\n' "${missing[@]}" >&2
  die "every identity value is required; copy them from Partner Center > Product identity (see --help)"
fi

# The manifest schema's rules: Name is 3-50 of A-Z a-z 0-9 . - ; Publisher is a distinguished name
# that Partner Center gives as "CN=..."; the Store wants revision 0.
[[ $identity_name =~ ^[-.A-Za-z0-9]{3,50}$ ]] ||
  die "IDENTITY_NAME '$identity_name' must be 3-50 characters of A-Z, a-z, 0-9, '.' and '-'"
[[ $publisher == CN=* ]] || die "PUBLISHER must start with 'CN=' (got '$publisher')"
[ ${#publisher} -le 8192 ] || die "PUBLISHER is longer than 8192 characters"
[ ${#publisher_display_name} -le 256 ] || die "PUBLISHER_DISPLAY_NAME is longer than 256 characters"
if [[ $version =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)(\.([0-9]+))?$ ]]; then
  [ -z "${BASH_REMATCH[5]}" ] || [ "${BASH_REMATCH[5]}" = 0 ] ||
    die "VERSION '$version': the fourth part must be 0 (the Store reserves it)"
  for part in "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "${BASH_REMATCH[3]}"; do
    [ "$part" -le 65535 ] || die "VERSION '$version': each part must be at most 65535"
  done
  version3="${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.${BASH_REMATCH[3]}"
  version4="$version3.0"
else
  die "VERSION '$version' must look like 0.9.0 or 0.9.0.0"
fi

template="$root/packaging/windows/msix/AppxManifest.xml.in"
assets="$root/packaging/windows/msix/Assets"
[ -f "$template" ] || die "$template is missing"
[ -d "$assets" ] || die "$assets is missing (assets/icon/render-msix.sh renders it)"
[ -d "$input" ] || die "input folder $input doesn't exist (see --help for how to get the release zip)"
[ -f "$input/Filewinch.exe" ] || die "$input has no Filewinch.exe"
for f in filewinch.ico LICENSE README.md; do
  [ -f "$input/$f" ] || die "$input has no $f; is it the unzipped release zip?"
done
# The release zip is normally unzipped beside itself; when it is, its name must carry VERSION.
zip_guess=$(ls "$(dirname "$input")"/Filewinch-*-windows-x64.zip 2>/dev/null | head -n 1 || true)
if [ -n "$zip_guess" ] && [[ $zip_guess != *"Filewinch-$version3-windows-x64.zip" ]]; then
  die "VERSION $version3 doesn't match the release zip beside the input ($(basename "$zip_guess"))"
fi

makemsix=${MAKEMSIX:-}
if [ -z "$makemsix" ]; then
  if command -v makemsix >/dev/null; then
    makemsix=$(command -v makemsix)
  else
    makemsix="$(dirname "$root")/tools/msix-packaging/build-pack/bin/makemsix"
  fi
fi
[ -x "$makemsix" ] || die "makemsix not found (set MAKEMSIX=/path/to/makemsix; see --help)"

xml_escape() {
  local s=$1
  s=${s//&/&amp;}; s=${s//</&lt;}; s=${s//>/&gt;}; s=${s//\"/&quot;}; s=${s//\'/&apos;}
  printf '%s' "$s"
}
manifest=$(<"$template")
manifest=${manifest//@IDENTITY_NAME@/$(xml_escape "$identity_name")}
manifest=${manifest//@PUBLISHER@/$(xml_escape "$publisher")}
manifest=${manifest//@PUBLISHER_DISPLAY_NAME@/$(xml_escape "$publisher_display_name")}
manifest=${manifest//@VERSION@/$version4}
[[ $manifest != *@[A-Z_]*@* ]] || die "the manifest still has a placeholder after filling it in"

out_dir="$root/dist/windows/msix"
n=1
while [ -e "$out_dir/build/$n" ]; do n=$((n + 1)); done
build="$out_dir/build/$n"
layout="$build/layout"
mkdir -p "$layout/Assets"
printf '%s\n' "$manifest" >"$layout/AppxManifest.xml"
if command -v xmllint >/dev/null; then
  xmllint --noout "$layout/AppxManifest.xml" || die "the filled-in manifest isn't well-formed XML"
fi
cp "$input/Filewinch.exe" "$input/filewinch.ico" "$input/LICENSE" "$input/README.md" "$layout/"
cp "$assets"/*.png "$layout/Assets/"

msix="$out_dir/Filewinch-$version3-x64.msix"
building="$build/Filewinch-$version3-x64.msix"
echo "== $makemsix pack -d $layout -p $building"
"$makemsix" pack -d "$layout" -p "$building" || die "makemsix pack failed (layout kept in $layout)"
[ -s "$building" ] || die "makemsix pack finished but $building is missing"
cp "$building" "$msix.building"
mv -f "$msix.building" "$msix"
echo "wrote $msix (unsigned; upload it to Partner Center, which signs it)"
