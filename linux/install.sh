#!/bin/sh
# Install Typeslip for the current user. No root needed.
#
#   ./install.sh [speech-model-folder]   install or update
#   ./install.sh --uninstall             remove (settings and history are kept)
set -eu
cd "$(dirname "$0")"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
binary="$HOME/.local/bin/typeslip"
entry="$data/applications/app.typeslip.linux.desktop"
icon="$data/icons/hicolor/scalable/apps/app.typeslip.linux.svg"
fonts="$data/fonts/typeslip"
model_name=parakeet-tdt-0.6b-v3-int8

# Files left by an install made when this was called Notype.
remove_old_install() {
    rm -f "$HOME/.local/bin/notype-linux" "$data/applications/so.notype.linux.desktop" \
        "$data/icons/hicolor/1024x1024/apps/so.notype.linux.png"
    rm -rf "$data/fonts/notype"
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$binary" "$entry" "$icon" "$config/autostart/app.typeslip.linux.desktop"
    rm -rf "$fonts"
    remove_old_install
    echo "Typeslip removed. Settings and history remain in $config/typeslip and $data/typeslip."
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
[ -x target/release/typeslip ] || { echo "Build Typeslip first: cargo build --release" >&2; exit 1; }

install -Dm755 target/release/typeslip "$binary"
install -Dm644 resources/app.typeslip.linux.svg "$icon"
# The typefaces of the window and floating bar, with their licenses.
mkdir -p "$fonts"
install -m644 ../Resources/Fonts/*.ttf ../Resources/Fonts/*.txt "$fonts/"
if command -v fc-cache >/dev/null 2>&1; then fc-cache -f "$fonts"; fi

mkdir -p "$(dirname "$entry")"
sed "s|^Exec=.*|Exec=$binary|" resources/app.typeslip.linux.desktop >"$entry"

# Bring settings, notes and statistics over from the old name.
for root in "$config" "$data"; do
    if [ -d "$root/notype" ] && [ ! -e "$root/typeslip" ]; then
        mv "$root/notype" "$root/typeslip"
        # Permission to type belonged to the old name.
        rm -f "$root/typeslip/typing.token"
    fi
done
old_autostart="$config/autostart/so.notype.linux.desktop"
if [ -f "$old_autostart" ]; then
    sed "s|^Exec=.*|Exec=\"$binary\" --background|; s|^Name=.*|Name=Typeslip|; s|^Icon=.*|Icon=app.typeslip.linux|" \
        "$old_autostart" >"$config/autostart/app.typeslip.linux.desktop"
    rm -f "$old_autostart"
fi
remove_old_install

# Typeslip only writes into a private folder.
mkdir -p "$data/typeslip/models"
chmod 700 "$data/typeslip"
if [ -n "$model" ]; then
    ln -sfn "$(realpath "$model")" "$data/typeslip/models/$model_name"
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
for library in "$data"/typeslip/runtime/libonnxruntime.so* /usr/lib/x86_64-linux-gnu/libonnxruntime.so* \
    /usr/lib/aarch64-linux-gnu/libonnxruntime.so* /usr/lib64/libonnxruntime.so* \
    /usr/lib/libonnxruntime.so* /usr/local/lib/libonnxruntime.so*; do
    [ -e "$library" ] && runtime=$library
done
[ -n "$runtime" ] ||
    echo "Note: ONNX Runtime 1.17 or newer is missing; speech will not be recognised. See the README."
[ -d "$data/typeslip/models/$model_name" ] ||
    echo "Note: no speech model yet. Choose its folder inside Typeslip, or rerun: ./install.sh /path/to/$model_name"
echo "Installed. Open Typeslip from your app launcher."
