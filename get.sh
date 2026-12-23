#!/bin/sh
# Install or update Wtype on Linux with one command:
#
#   curl -fsSL https://raw.githubusercontent.com/MrinallSamal-byte/Wtype/main/get.sh | sh
#
# Run it as yourself. It asks for sudo only to install system packages.
set -eu

repo=https://github.com/MrinallSamal-byte/Wtype.git
model_url=https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/main
model_name=parakeet-tdt-0.6b-v3-int8
model_files="encoder-model.int8.onnx decoder_joint-model.int8.onnx vocab.txt"
runtime_version=1.23.2

say() { printf '\n==> %s\n' "$1"; }
die() {
    echo "Wtype: $1" >&2
    exit 1
}
has() { command -v "$1" >/dev/null 2>&1; }
# Package managers must not read the rest of this script from the pipe.
admin() {
    if [ "$(id -u)" = 0 ]; then "$@" </dev/null; else sudo "$@" </dev/null; fi
}

# Extra tools some desktops need before Wtype can type into other apps.
typing_tools() {
    desktop=$(echo "${XDG_CURRENT_DESKTOP:-}" | tr 'A-Z' 'a-z')
    case "${XDG_SESSION_TYPE:-}:$desktop" in
        x11:*) echo xdotool ;;
        wayland:*gnome* | wayland:*kde*) ;;
        wayland:*) echo wtype ;;
    esac
}

# Sets need_runtime when the distribution has no ONNX Runtime package.
packages() {
    need_runtime=
    if has apt-get; then
        admin apt-get update
        runtime=
        for name in libonnxruntime1.23 libonnxruntime1.21; do
            if apt-cache show "$name" >/dev/null 2>&1; then
                runtime=$name
                break
            fi
        done
        [ -n "$runtime" ] || need_runtime=1
        # shellcheck disable=SC2046,SC2086
        admin apt-get install -y git curl build-essential pkg-config libgtk-4-dev \
            libasound2-dev libdbus-1-dev xclip ffmpeg $runtime $(typing_tools)
    elif has dnf; then
        # shellcheck disable=SC2046
        admin dnf install -y git curl gcc pkgconf-pkg-config gtk4-devel alsa-lib-devel \
            dbus-devel onnxruntime xclip ffmpeg-free $(typing_tools)
    elif has pacman; then
        # shellcheck disable=SC2046
        admin pacman -S --needed --noconfirm git curl base-devel gtk4 alsa-lib dbus \
            onnxruntime-cpu xclip ffmpeg $(typing_tools)
    else
        die "this script knows apt, dnf and pacman. See the README to install by hand."
    fi
}

rust_is_new_enough() {
    has cargo && cargo --version 2>/dev/null |
        awk '{ split($2, v, "."); exit !(v[1] > 1 || v[2] >= 89) }'
}

rust() {
    PATH="$HOME/.cargo/bin:$PATH"
    rust_is_new_enough && return 0
    say "Installing Rust with rustup"
    if has rustup; then
        rustup toolchain install stable --profile minimal
        rustup default stable
    else
        curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs |
            sh -s -- -y --profile minimal
    fi
    rust_is_new_enough || die "Rust 1.89 or newer is needed."
}

have_model() {
    for file in $model_files; do
        [ -f "$1/$file" ] || return 1
    done
}

download_model() {
    mkdir -p "$1"
    for file in $model_files; do
        [ -f "$1/$file" ] && continue
        curl -fL --progress-bar -o "$1/$file.part" "$model_url/$file"
        mv "$1/$file.part" "$1/$file"
    done
}

# For distributions without a package: the official release, for this user only.
download_runtime() {
    folder="$1/runtime"
    [ -e "$folder/libonnxruntime.so.$runtime_version" ] && return 0
    case "$(uname -m)" in
        x86_64) arch=x64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) die "no ONNX Runtime download for $(uname -m)." ;;
    esac
    say "Downloading ONNX Runtime $runtime_version"
    name=onnxruntime-linux-$arch-$runtime_version
    scratch=$(mktemp -d)
    curl -fL --progress-bar -o "$scratch/runtime.tgz" \
        "https://github.com/microsoft/onnxruntime/releases/download/v$runtime_version/$name.tgz"
    tar -xzf "$scratch/runtime.tgz" -C "$scratch"
    mkdir -p "$folder"
    cp "$scratch/$name/lib/libonnxruntime.so.$runtime_version" "$folder/"
    rm -rf "$scratch"
}

main() {
    [ "$(uname -s)" = Linux ] || die "Wtype runs on Linux only."
    data="${XDG_DATA_HOME:-$HOME/.local/share}/wtype-voice"
    source="$HOME/.local/src/Wtype"

    say "Installing system packages"
    packages
    rust

    say "Getting the code"
    if [ -d "$source/.git" ]; then
        git -C "$source" pull --ff-only
    else
        git clone --depth 1 "$repo" "$source"
    fi

    model=
    if ! have_model "$data/models/$model_name"; then
        say "Downloading the speech model (about 670 MB, once)"
        if [ -d "$data/models/$model_name" ] && [ ! -L "$data/models/$model_name" ]; then
            # A real folder with files missing: fill it where it is.
            download_model "$data/models/$model_name"
        else
            model="$HOME/parakeet"
            download_model "$model"
        fi
    fi

    say "Building and installing"
    if [ -n "$model" ]; then
        "$source/linux/install.sh" "$model"
    else
        "$source/linux/install.sh"
    fi
    [ -z "$need_runtime" ] || download_runtime "$data"

    say "Done. Open Wtype from your app launcher."
}

# Everything is inside functions, so a cut-off download runs nothing.
main
