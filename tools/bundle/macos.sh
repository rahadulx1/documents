#!/bin/sh
# Builds Documents.app: a release build of the documents binary, wrapped in a macOS
# application bundle with its Info.plist (document types, so Finder offers
# documents under "Open With") and icon, then signed.
#
#   tools/bundle/macos.sh [--zip] [--dmg] [--universal] [--no-build]
#
# The bundle lands in <target>/dist/bundle/Documents.app; --zip and --dmg
# also pack it next to the bundle as documents-<version>-macos-<arch>.zip/.dmg.
# --universal builds for both Apple silicon and Intel (both rustup
# targets must be installed) and joins them with lipo; <arch> is then
# "universal".
# Uses only stock macOS tools (sips, iconutil, plutil, codesign, ditto,
# hdiutil).
#
# Signing: DOCUMENTS_CODESIGN_IDENTITY names the identity to sign with; it
# defaults to "-", an ad-hoc signature, which runs on this Mac but not
# past Gatekeeper on another. A real "Developer ID Application: ..."
# identity also turns on the hardened runtime and a secure timestamp, as
# notarisation needs (notarytool submission is not done here yet).
# DOCUMENTS_CODESIGN=0 skips signing altogether.
set -eu

# "release" links faster, for trying things out.
profile=${DOCUMENTS_PROFILE:-dist}

zip=0
dmg=0
build=1
universal=0
for arg in "$@"; do
    case "$arg" in
        --zip) zip=1 ;;
        --dmg) dmg=1 ;;
        --universal) universal=1 ;;
        --no-build) build=0 ;;
        -h | --help)
            sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "macos.sh: unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

target=$(cargo metadata --no-deps --format-version 1 | plutil -extract target_directory raw -o - -)
arch=$(uname -m)
features=""
if [ "$universal" = 1 ]; then
    triples="aarch64-apple-darwin x86_64-apple-darwin"
    if [ "$build" = 1 ]; then
        for triple in $triples; do
            # shellcheck disable=SC2086 # features are split on purpose
            cargo build --profile "$profile" --locked -p documents $features --target "$triple"
        done
    fi
    slices=""
    for triple in $triples; do
        slice="$target/$triple/$profile/documents"
        [ -x "$slice" ] || { echo "macos.sh: no release binary at $slice" >&2; exit 1; }
        slices="$slices $slice"
    done
    mkdir -p "$target/$profile"
    binary="$target/$profile/documents-universal"
    # shellcheck disable=SC2086 # the slice paths are split on purpose
    lipo -create -output "$binary" $slices
    arch=universal
else
    if [ "$build" = 1 ]; then
        # shellcheck disable=SC2086 # features are split on purpose
        cargo build --profile "$profile" --locked -p documents $features
    fi
    binary="$target/$profile/documents"
    [ -x "$binary" ] || { echo "macos.sh: no release binary at $binary" >&2; exit 1; }
fi

# The package id ends in "#<version>" (or "#documents@<version>").
pkgid=$(cargo pkgid -p documents)
version=${pkgid##*#}
version=${version##*@}
# The oldest macOS the binary was linked for, as the loader will check it.
min_os=$(vtool -show-build "$binary" 2>/dev/null | awk '/minos/ { print $2; exit }')
min_os=${min_os:-11.0}

out="$target/$profile/bundle"
app="$out/Documents.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/documents"

# The icon: every size iconutil wants, scaled from the 1024px source.
iconset="$out/documents.iconset"
rm -rf "$iconset"
mkdir -p "$iconset"
source_icon="$root/assets/icon/documents-1024.png"
for size in 16 32 128 256 512; do
    double=$((size * 2))
    sips -z "$size" "$size" "$source_icon" --out "$iconset/icon_${size}x${size}.png" > /dev/null
    sips -z "$double" "$double" "$source_icon" --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/documents.icns"
rm -rf "$iconset"

{
    cat << EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>documents</string>
	<key>CFBundleIconFile</key>
	<string>documents</string>
	<key>CFBundleIdentifier</key>
	<string>io.github.rahadulx1.documents</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>Documents</string>
	<key>CFBundleDisplayName</key>
	<string>Documents</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$version</string>
	<key>CFBundleVersion</key>
	<string>$version</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.productivity</string>
	<key>LSEnvironment</key>
	<dict>
		<key>MallocLargeCache</key>
		<string>0</string>
	</dict>
	<key>LSMinimumSystemVersion</key>
	<string>$min_os</string>
	<key>NSLocalNetworkUsageDescription</key>
	<string>Documents looks for scanners on your network when you choose Scan.</string>
	<key>NSBonjourServices</key>
	<array>
		<string>_uscan._tcp</string>
		<string>_uscans._tcp</string>
	</array>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key>
	<true/>
	<key>NSHumanReadableCopyright</key>
	<string>Licensed under MIT or Apache-2.0.</string>
	<key>CFBundleDocumentTypes</key>
	<array>
EOF
    printf '\t\t<dict>\n\t\t\t<key>CFBundleTypeName</key>\n\t\t\t<string>PDF Document</string>\n'
    printf '\t\t\t<key>CFBundleTypeRole</key>\n\t\t\t<string>Editor</string>\n'
    # Alternate: offered under "Open With", never made the default without being asked.
    printf '\t\t\t<key>LSHandlerRank</key>\n\t\t\t<string>Alternate</string>\n'
    printf '\t\t\t<key>LSItemContentTypes</key>\n\t\t\t<array>\n\t\t\t\t<string>com.adobe.pdf</string>\n\t\t\t</array>\n\t\t</dict>\n'
    printf '\t</array>\n</dict>\n</plist>\n'
} > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

if [ "${DOCUMENTS_CODESIGN:-1}" != 0 ]; then
    identity=${DOCUMENTS_CODESIGN_IDENTITY:--}
    if [ "$identity" = - ]; then
        codesign --force --sign - "$app"
    else
        codesign --force --sign "$identity" --options runtime --timestamp "$app"
    fi
    codesign --verify --strict "$app"
fi

echo "built $app ($version, $arch, macOS $min_os+)"

name="documents-$version-macos-$arch"
if [ "$zip" = 1 ]; then
    rm -f "$out/$name.zip"
    ditto -c -k --keepParent "$app" "$out/$name.zip"
    echo "packed $out/$name.zip"
fi
if [ "$dmg" = 1 ]; then
    rm -f "$out/$name.dmg"
    # The disk image shows the app beside a link to Applications, to drag
    # it onto.
    stage="$out/dmg"
    rm -rf "$stage"
    mkdir -p "$stage"
    ditto "$app" "$stage/Documents.app"
    ln -s /Applications "$stage/Applications"
    hdiutil create -quiet -volname Documents -srcfolder "$stage" -format UDZO "$out/$name.dmg"
    rm -rf "$stage"
    echo "packed $out/$name.dmg"
fi
