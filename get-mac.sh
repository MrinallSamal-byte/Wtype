#!/bin/sh
# Install or update Wtype on macOS with one command:
#
#   curl -fsSL https://raw.githubusercontent.com/MrinallSamal-byte/Wtype/main/get-mac.sh | sh
#
# Needs Homebrew (https://brew.sh). For testing: WTYPE_SOURCE builds an existing
# checkout, and WTYPE_SKIP_MODEL=1 leaves the speech model out.
set -eu

repo=https://github.com/MrinallSamal-byte/Wtype.git
# A fixed revision, the one Wtype is tested with.
model_url=https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/58ad42ca7cd6be27495249391ac7ad53db30d16e
model_name=parakeet-tdt-0.6b-v3-int8
model_files="encoder-model.int8.onnx decoder_joint-model.int8.onnx vocab.txt"

say() { printf '\n==> %s\n' "$1"; }
die() {
    echo "Wtype: $1" >&2
    exit 1
}
has() { command -v "$1" >/dev/null 2>&1; }
matches() { [ "$(shasum -a 256 "$1" | cut -d ' ' -f 1)" = "$2" ]; }

model_sha() {
    case "$1" in
        encoder-model.int8.onnx) echo 6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09 ;;
        decoder_joint-model.int8.onnx) echo eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70 ;;
        vocab.txt) echo d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d ;;
    esac
}

download_model() {
    mkdir -p "$1"
    for file in $model_files; do
        sha=$(model_sha "$file")
        [ -f "$1/$file" ] && matches "$1/$file" "$sha" && continue
        curl -fL --progress-bar -o "$1/$file.part" "$model_url/$file"
        if ! matches "$1/$file.part" "$sha"; then
            rm -f "$1/$file.part"
            die "checksum mismatch for $file. Try again."
        fi
        mv "$1/$file.part" "$1/$file"
    done
}

# The app bundle is what macOS grants microphone and Accessibility access to.
bundle() {
    app="$HOME/Applications/Wtype.app"
    mkdir -p "$app/Contents/MacOS"
    cp "$1/linux/target/release/wtype-voice" "$app/Contents/MacOS/wtype-voice"
    cat >"$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Wtype</string>
  <key>CFBundleIdentifier</key><string>app.wtype.mac</string>
  <key>CFBundleExecutable</key><string>wtype-voice</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>Wtype listens only while you dictate, and recognises speech on this Mac.</string>
</dict>
</plist>
PLIST
    codesign --force --sign - "$app"
}

main() {
    [ "$(uname -s)" = Darwin ] || die "this installer is for macOS."
    has brew || die "Homebrew is needed. Install it from https://brew.sh, then run this again."
    source="${WTYPE_SOURCE:-$HOME/.local/src/Wtype}"
    data="$HOME/.local/share/wtype-voice"

    say "Installing packages with Homebrew"
    brew install gtk4 pkgconf onnxruntime </dev/null
    has cargo || brew install rust </dev/null

    say "Getting the code"
    if [ -n "${WTYPE_SOURCE:-}" ]; then
        echo "Using $source"
    elif [ -d "$source/.git" ]; then
        git -C "$source" pull --ff-only
    else
        git clone --depth 1 "$repo" "$source"
    fi

    say "Building (a few minutes the first time)"
    (cd "$source/linux" && cargo build --release --locked)
    bundle "$source"
    mkdir -p "$HOME/Library/Fonts"
    cp "$source"/Resources/Fonts/*.ttf "$HOME/Library/Fonts/"

    # Wtype only writes into a private folder.
    mkdir -p "$data/models"
    chmod 700 "$data"
    if [ -z "${WTYPE_SKIP_MODEL:-}" ]; then
        say "Checking the speech model (about 670 MB, downloaded once)"
        download_model "$data/models/$model_name"
    fi

    say "Done. Open Wtype from the Applications folder in your home folder."
}

# Everything is inside functions, so a cut-off download runs nothing.
main
