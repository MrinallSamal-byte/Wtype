#!/bin/sh
# Install Notype for the current user. No root needed.
#
#   ./install.sh [speech-model-folder]   install or update
#   ./install.sh --uninstall             remove (settings and history are kept)
set -eu
cd "$(dirname "$0")"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
binary="$HOME/.local/bin/notype-linux"
entry="$data/applications/so.notype.linux.desktop"
icon="$data/icons/hicolor/1024x1024/apps/so.notype.linux.png"
fonts="$data/fonts/notype"
model_name=parakeet-tdt-0.6b-v3-int8

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$binary" "$entry" "$icon" "$config/autostart/so.notype.linux.desktop"
    rm -rf "$fonts"
    echo "Notype removed. Settings and history remain in $config/notype and $data/notype."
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
[ -x target/release/notype-linux ] || { echo "Build Notype first: cargo build --release" >&2; exit 1; }

install -Dm755 target/release/notype-linux "$binary"
install -Dm644 ../Resources/AppIcon-Source.png "$icon"
# The typefaces of the window and floating bar, with their licenses.
mkdir -p "$fonts"
install -m644 ../Resources/Fonts/*.ttf ../Resources/Fonts/*.txt "$fonts/"
if command -v fc-cache >/dev/null 2>&1; then fc-cache -f "$fonts"; fi

mkdir -p "$(dirname "$entry")"
sed "s|^Exec=.*|Exec=$binary|" resources/so.notype.linux.desktop >"$entry"

# Notype only writes into a private folder.
mkdir -p "$data/notype/models"
chmod 700 "$data/notype"
if [ -n "$model" ]; then
    ln -sfn "$(realpath "$model")" "$data/notype/models/$model_name"
fi

for tool in xclip; do
    command -v "$tool" >/dev/null 2>&1 || echo "Note: install $tool for instant paste (typing still works)."
done
[ -d "$data/notype/models/$model_name" ] ||
    echo "Note: no speech model yet. Choose its folder inside Notype, or rerun: ./install.sh /path/to/$model_name"
echo "Installed. Open Notype from your app launcher."
