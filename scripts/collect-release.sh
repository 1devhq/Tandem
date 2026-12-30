#!/usr/bin/env bash
set -euo pipefail

platform=${1:?platform required}
target=src-tauri/target/release
mkdir -p release
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

one_file() {
    if [[ $# -ne 1 || ! -e "$1" ]]; then
        echo "Expected exactly one build artifact, got: $*" >&2
        exit 1
    fi
    printf '%s\n' "$1"
}

case "$platform" in
    linux-x86_64)
        binary="$target/tandem"
        deb=$(one_file "$target"/bundle/deb/*.deb)
        image=$(one_file "$target"/bundle/appimage/*.AppImage)
        install -m 755 "$binary" release/Tandem-linux-x86_64-setup
        install -m 755 "$binary" release/Tandem-linux-x86_64-portable
        cp "$deb" release/Tandem-linux-x86_64-stationary.deb
        install -m 755 "$image" release/Tandem-linux-x86_64-setup.AppImage
        install -m 755 "$image" release/Tandem-linux-x86_64-portable.AppImage

        # A portable DEB is an extract-only archive, not a system-wide installer.
        # It carries the same dependency declaration but a separate package name.
        pkg="$stage/portable-deb"
        mkdir -p "$pkg/DEBIAN" "$pkg/opt/tandem-portable"
        install -m 755 "$binary" "$pkg/opt/tandem-portable/tandem-portable"
        {
            printf 'Package: tandem-portable\n'
            printf 'Version: %s\n' "$(dpkg-deb -f "$deb" Version)"
            printf 'Architecture: %s\n' "$(dpkg-deb -f "$deb" Architecture)"
            printf 'Maintainer: Tandem project\n'
            deps=$(dpkg-deb -f "$deb" Depends)
            if [[ -n "$deps" ]]; then printf 'Depends: %s\n' "$deps"; fi
            printf 'Description: Tandem extract-only portable distribution\n'
        } > "$pkg/DEBIAN/control"
        dpkg-deb --root-owner-group --build "$pkg" release/Tandem-linux-x86_64-portable.deb
        dpkg-deb --contents release/Tandem-linux-x86_64-portable.deb
        ;;
    macos-silicon|macos-intel)
        app=$(one_file "$target"/bundle/macos/*.app)
        binary="$target/tandem"
        for mode in stationary portable; do
            folder="$stage/$mode"
            mkdir -p "$folder"
            if [[ "$mode" == portable ]]; then
                ditto "$app" "$folder/Tandem Portable.app"
                install -m 755 "$binary" "$folder/tandem-portable"
                printf '%s\n' 'Copy Tandem Portable.app OR tandem-portable to a writable folder before launching. TandemData is created beside it.' > "$folder/PORTABLE.txt"
            else
                ditto "$app" "$folder/Tandem.app"
                pkgbuild --component "$app" --install-location /Applications "$folder/Tandem Installer.pkg"
                pkgutil --payload-files "$folder/Tandem Installer.pkg" > "$stage/pkg-payload.txt"
                test -s "$stage/pkg-payload.txt"
                install -m 755 "$binary" "$folder/tandem-setup"
                ln -s /Applications "$folder/Applications"
                printf '%s\n' 'Open Tandem Installer.pkg (or run tandem-setup) to install Tandem into Applications. Alternatively drag Tandem.app into Applications.' > "$folder/INSTALL.txt"
            fi
            hdiutil create -volname "Tandem $mode" -srcfolder "$folder" -format UDZO -ov "release/Tandem-$platform-$mode.dmg"
            hdiutil verify "release/Tandem-$platform-$mode.dmg"
        done
        ;;
    windows-x86_64)
        binary="$target/tandem.exe"
        setup=$(one_file "$target"/bundle/nsis/*.exe)
        cp "$setup" release/Tandem-windows-x86_64-setup.exe
        cp "$binary" release/Tandem-windows-x86_64-portable.exe
        ;;
    *)
        echo "Unknown release platform: $platform" >&2
        exit 1
        ;;
esac

for file in release/*; do
    test -s "$file"
done
ls -lh release
