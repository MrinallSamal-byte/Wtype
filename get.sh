#!/bin/sh
# Install or update Wtype on Linux with one command:
#
#   curl -fsSL https://raw.githubusercontent.com/MrinallSamal-byte/Wtype/main/get.sh | sh
#
# Run it as yourself. It asks for sudo only to install system packages.
# For testing: WTYPE_SOURCE builds an existing checkout, and WTYPE_SKIP_MODEL=1
# leaves the speech model out.
set -eu

repo=https://github.com/MrinallSamal-byte/Wtype.git
# A fixed revision, the one Wtype is tested with. Its files have different
# contents from the newest ones, so change the checksums along with it.
model_revision=58ad42ca7cd6be27495249391ac7ad53db30d16e
model_url=https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/$model_revision
model_name=parakeet-tdt-0.6b-v3-int8
model_files="encoder-model.int8.onnx decoder_joint-model.int8.onnx vocab.txt"
runtime_version=1.23.2
# SHA-256 of the official release archives for that version.
runtime_sha_x64=1fa4dcaef22f6f7d5cd81b28c2800414350c10116f5fdd46a2160082551c5f9b
runtime_sha_aarch64=7c63c73560ed76b1fac6cff8204ffe34fe180e70d6582b5332ec094810241e5c

say() { printf '\n==> %s\n' "$1"; }
die() {
    echo "Wtype: $1" >&2
    exit 1
}
has() { command -v "$1" >/dev/null 2>&1; }
matches() { [ "$(sha256sum "$1" | cut -d ' ' -f 1)" = "$2" ]; }
# Delete a download that is not the file expected, and stop.
verify() {
    matches "$1" "$2" && return 0
    rm -f "$1"
    die "checksum mismatch for $(basename "${1%.part}"). Nothing from it was installed; try again."
}

model_sha() {
    case "$1" in
        encoder-model.int8.onnx) echo 6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09 ;;
        decoder_joint-model.int8.onnx) echo eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70 ;;
        vocab.txt) echo d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d ;;
    esac
}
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
        sha=$(model_sha "$file")
        # A file already there is kept only if it is the right one.
        [ -f "$1/$file" ] && matches "$1/$file" "$sha" && continue
        curl -fL --progress-bar -o "$1/$file.part" "$model_url/$file"
        verify "$1/$file.part" "$sha"
        mv "$1/$file.part" "$1/$file"
    done
}

# For distributions without a package: the official release, for this user only.
download_runtime() {
    folder="$1/runtime"
    [ -e "$folder/libonnxruntime.so.$runtime_version" ] && return 0
    case "$(uname -m)" in
        x86_64) arch=x64 sha=$runtime_sha_x64 ;;
        aarch64 | arm64) arch=aarch64 sha=$runtime_sha_aarch64 ;;
        *) die "no ONNX Runtime download for $(uname -m)." ;;
    esac
    say "Downloading ONNX Runtime $runtime_version"
    name=onnxruntime-linux-$arch-$runtime_version
    scratch=$(mktemp -d)
    curl -fL --progress-bar -o "$scratch/runtime.tgz" \
        "https://github.com/microsoft/onnxruntime/releases/download/v$runtime_version/$name.tgz"
    verify "$scratch/runtime.tgz" "$sha"
    tar -xzf "$scratch/runtime.tgz" -C "$scratch"
    mkdir -p "$folder"
    cp "$scratch/$name/lib/libonnxruntime.so.$runtime_version" "$folder/"
    rm -rf "$scratch"
}

main() {
    [ "$(uname -s)" = Linux ] || die "this installer is for Linux. See the README for Windows and macOS."
    data="${XDG_DATA_HOME:-$HOME/.local/share}/wtype-voice"
    source="${WTYPE_SOURCE:-$HOME/.local/src/Wtype}"

    say "Installing system packages"
    packages
    rust

    say "Getting the code"
    if [ -n "${WTYPE_SOURCE:-}" ]; then
        echo "Using $source"
    elif [ -d "$source/.git" ]; then
        git -C "$source" pull --ff-only
    else
        git clone --depth 1 "$repo" "$source"
    fi

    model=
    if [ -z "${WTYPE_SKIP_MODEL:-}" ] && ! have_model "$data/models/$model_name"; then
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
