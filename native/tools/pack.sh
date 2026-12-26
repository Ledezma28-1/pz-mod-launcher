set -e
cd "$(dirname "$0")/.."
[ -f ../meter/out/pzmm-meter-zb2.jar ] || { echo "first: sh meter/build.sh"; exit 1; }
exe=; case "$(uname -s)" in MINGW*|MSYS*) exe=.exe ;; esac
if [ -z "$PROGRAM" ]; then
  cargo build --release
  PROGRAM=target/release/pzmm-native$exe
fi
mkdir -p target/release
cp "$PROGRAM" "target/release/pz-mod-manager$exe"
tauri() { node ../node_modules/@tauri-apps/cli/tauri.js "$@"; }
[ -n "$TAURI_SIGNING_PRIVATE_KEY" ] || plain='{"bundle":{"createUpdaterArtifacts":false}}'
if [ -n "$exe" ]; then
  tauri bundle --bundles nsis ${CONF:+--config "$CONF"} ${plain:+--config "$plain"}
  exit
fi

strip target/release/pz-mod-manager
B=target/release/bundle; rm -rf $B
tauri bundle --bundles deb ${CONF:+--config "$CONF"} ${plain:+--config "$plain"}
deb=$(ls $B/deb/*.deb); name=$(basename "$deb" .deb); version=$(echo "$name" | sed 's/.*_\(.*\)_amd64/\1/')
rm -f "$deb.sig"; tree=$B/tree; dpkg-deb -R "$deb" $tree
sed -i 's/^Depends:.*/Depends: libc6, libstdc++6, libfontconfig1, libfreetype6, libxkbcommon0, libxkbcommon-x11-0, curl, xdg-utils/' $tree/DEBIAN/control
dpkg-deb --root-owner-group -b $tree "$deb"
rm -rf $tree/DEBIAN; mkdir -p $B/appimage
image="$(pwd)/$B/appimage/$name.AppImage"
desktop=$(ls $tree/usr/share/applications/*.desktop)
tools=${LINUXDEPLOY:-$HOME/.cache/tauri}
PATH="$tools:$PATH" APPIMAGE_EXTRACT_AND_RUN=1 LDAI_OUTPUT="$image" OUTPUT="$image" ARCH=x86_64 \
  "$(ls "$tools"/linuxdeploy-*x86_64.AppImage | head -1)" --appdir $tree --desktop-file "$desktop" --output appimage
rm -rf $tree
[ -z "$TAURI_SIGNING_PRIVATE_KEY" ] || tauri signer sign --app-version "$version" "$image"
