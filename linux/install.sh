#!/bin/sh
# Install Wtype for the current user. No root needed.
#
#   ./install.sh [speech-model-folder]   install or update
#   ./install.sh --uninstall             remove (settings and history are kept)
set -eu
cd "$(dirname "$0")"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
binary="$HOME/.local/bin/wtype-voice"
entry="$data/applications/app.wtype.linux.desktop"
icon="$data/icons/hicolor/scalable/apps/app.wtype.linux.svg"
fonts="$data/fonts/wtype-voice"
model_name=parakeet-tdt-0.6b-v3-int8

# Files left by installs made under the earlier names.
remove_old_install() {
    for old in notype-linux typeslip; do rm -f "$HOME/.local/bin/$old"; done
    for old in so.notype.linux app.typeslip.linux; do
        rm -f "$data/applications/$old.desktop" "$data/icons/hicolor/1024x1024/apps/$old.png" \
            "$data/icons/hicolor/scalable/apps/$old.svg"
    done
    rm -rf "$data/fonts/notype" "$data/fonts/typeslip"
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$binary" "$entry" "$icon" "$config/autostart/app.wtype.linux.desktop"
    rm -rf "$fonts"
    remove_old_install
    echo "Wtype removed. Settings and history remain in $config/wtype-voice and $data/wtype-voice."
    exit 0
fi

model="${1:-}"
if [ -n "$model" ]; then
    for file in encoder-model.int8.onnx decoder_joint-model.int8.onnx vocab.txt; do
        [ -f "$model/$file" ] || { echo "$model is missing $file" >&2; exit 1; }
    done
fi

if command -v cargo >/dev/null 2>&1; then
    # A private copy of the GTK headers, for machines without libgtk-4-dev.
    if ! pkg-config --exists gtk4 && [ -f "$HOME/.cache/notype-sdk/env.sh" ]; then
        . "$HOME/.cache/notype-sdk/env.sh"
    fi
    cargo build --release --locked
fi
[ -x target/release/wtype-voice ] || { echo "Build Wtype first: cargo build --release" >&2; exit 1; }

install -Dm755 target/release/wtype-voice "$binary"
install -Dm644 resources/app.wtype.linux.svg "$icon"
# The typefaces of the window and floating bar, with their licenses.
mkdir -p "$fonts"
install -m644 ../Resources/Fonts/*.ttf ../Resources/Fonts/*.txt "$fonts/"
if command -v fc-cache >/dev/null 2>&1; then fc-cache -f "$fonts"; fi

mkdir -p "$(dirname "$entry")"
sed "s|^Exec=.*|Exec=$binary|" resources/app.wtype.linux.desktop >"$entry"

# Bring settings, notes and statistics over from the earlier names.
for root in "$config" "$data"; do
    for old in typeslip notype; do
        if [ -d "$root/$old" ] && [ ! -e "$root/wtype-voice" ]; then
            mv "$root/$old" "$root/wtype-voice"
            # Permission to type belonged to the old name.
            rm -f "$root/wtype-voice/typing.token"
        fi
    done
done
for old in so.notype.linux app.typeslip.linux; do
    old_autostart="$config/autostart/$old.desktop"
    [ -f "$old_autostart" ] || continue
    sed "s|^Exec=.*|Exec=\"$binary\" --background|; s|^Name=.*|Name=Wtype|; s|^Icon=.*|Icon=app.wtype.linux|" \
        "$old_autostart" >"$config/autostart/app.wtype.linux.desktop"
    rm -f "$old_autostart"
done
remove_old_install

# Wtype only writes into a private folder.
mkdir -p "$data/wtype-voice/models"
chmod 700 "$data/wtype-voice"
if [ -n "$model" ]; then
    ln -sfn "$(realpath "$model")" "$data/wtype-voice/models/$model_name"
fi

want() {
    command -v "$1" >/dev/null 2>&1 || echo "Note: install $1 $2."
}
want xclip "to copy and paste text"
want ffmpeg "to transcribe audio and video files"
if [ "${XDG_SESSION_TYPE:-}" = x11 ]; then
    want xdotool "so text can be typed into other apps"
fi
case "${XDG_SESSION_TYPE:-}:$(echo "${XDG_CURRENT_DESKTOP:-}" | tr 'A-Z' 'a-z')" in
    wayland:*gnome* | wayland:*kde*) ;;
    wayland:*) want wtype "so text can be typed into other apps" ;;
esac
runtime=
for library in "$data"/wtype-voice/runtime/libonnxruntime.so* /usr/lib/x86_64-linux-gnu/libonnxruntime.so* \
    /usr/lib/aarch64-linux-gnu/libonnxruntime.so* /usr/lib64/libonnxruntime.so* \
    /usr/lib/libonnxruntime.so* /usr/local/lib/libonnxruntime.so*; do
    [ -e "$library" ] && runtime=$library
done
[ -n "$runtime" ] ||
    echo "Note: ONNX Runtime 1.17 or newer is missing; speech will not be recognised. See the README."
[ -d "$data/wtype-voice/models/$model_name" ] ||
    echo "Note: no speech model yet. Choose its folder inside Wtype, or rerun: ./install.sh /path/to/$model_name"
echo "Installed. Open Wtype from your app launcher."
