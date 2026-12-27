#!/bin/sh
# Builds documents's Windows installer: a release build of documents.exe (with its
# icon and version information, from crates/documents/build.rs) packed by Inno
# Setup into a per-user setup program that adds documents to Start, and to
# Explorer's "Open with" for PDF files.
#
#   tools/bundle/windows.sh [--target <triple>] [--no-build]
#
# Writes <target-dir>/installers/documents-<version>-windows-<arch>-setup.exe, and
# the same files as a .zip, and prints the installer's path last; <arch> is
# x86_64, or aarch64 with --target aarch64-pc-windows-msvc. Runs in Git Bash and needs Inno Setup 6: ISCC on
# PATH, in its default install directories, or named by DOCUMENTS_ISCC
# (`winget install JRSoftware.InnoSetup` or `choco install innosetup`).
# The installer is unsigned until a code signing certificate exists.
set -eu

triple=""
build=1
while [ $# -gt 0 ]; do
    case "$1" in
        --target) triple=$2; shift ;;
        --no-build) build=0 ;;
        -h | --help)
            sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "windows.sh: unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done
case "$triple" in
    "" | x86_64-pc-windows-msvc) arch=x86_64 ;;
    aarch64-pc-windows-msvc) arch=aarch64 ;;
    *)
        echo "windows.sh: no installer for target $triple" >&2
        exit 2
        ;;
esac

case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) ;;
    *)
        echo "windows.sh: run this on Windows, in Git Bash" >&2
        exit 1
        ;;
esac

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

iscc=${DOCUMENTS_ISCC:-}
if [ -z "$iscc" ]; then
    for candidate in \
        "$(command -v iscc || true)" \
        "${ProgramFiles:-C:/Program Files} (x86)/Inno Setup 6/ISCC.exe" \
        "${ProgramFiles:-C:/Program Files}/Inno Setup 6/ISCC.exe" \
        "${LOCALAPPDATA:-}/Programs/Inno Setup 6/ISCC.exe"; do
        if [ -n "$candidate" ] && [ -f "$candidate" ]; then
            iscc=$candidate
            break
        fi
    done
fi
[ -n "$iscc" ] || { echo "windows.sh: Inno Setup's ISCC not found; install Inno Setup 6 or set DOCUMENTS_ISCC" >&2; exit 1; }

if [ "$build" = 1 ]; then
    cargo build --profile dist --locked -p documents ${triple:+--target "$triple"}
fi

target=${CARGO_TARGET_DIR:-target}
mkdir -p "$target"
# Inno Setup takes relative paths from the script's folder, not from here.
target=$(cd "$target" && pwd)
release="$target/${triple:+$triple/}dist"
[ -f "$release/documents.exe" ] || { echo "windows.sh: no release binary at $release/documents.exe" >&2; exit 1; }

pkgid=$(cargo pkgid -p documents)
version=${pkgid##*#}
version=${version##*@}

dist="$target/installers"
mkdir -p "$dist"
# Git Bash would rewrite arguments that look like paths; pass Windows
# paths and keep it out of the way.
MSYS2_ARG_CONV_EXCL='*' "$iscc" -Q \
    "-DAppVersion=$version" \
    "-DSourceDir=$(cygpath -w "$release")" \
    "-DOutputDir=$(cygpath -w "$dist")" \
    "-DArch=$arch" \
    "$(cygpath -w "$root/tools/bundle/documents.iss")"
# The same files to unpack and start, for computers where nothing may be installed.
name="documents-$version-windows-$arch"
rm -rf "${dist:?}/$name" "$dist/$name.zip"
mkdir "$dist/$name"
cp "$release/documents.exe" NOTICE LICENSE-APACHE LICENSE-MIT "$dist/$name/"
powershell.exe -NoProfile -Command "Compress-Archive -Path '$(cygpath -w "$dist/$name")' -DestinationPath '$(cygpath -w "$dist/$name.zip")'"
rm -rf "${dist:?}/$name"
echo "$dist/$name-setup.exe"
