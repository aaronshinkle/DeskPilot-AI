#!/usr/bin/env bash
# Gets speech that runs on this computer: Parakeet and whisper.cpp to listen, and natural voices to
# read answers aloud. The package already has all of it in the folder "speech". This script is only for
# repairing that folder, and for making the package. No root password. About 1.3 GB. Needs curl.
# Run it again at any time: finished files stay. Usage: get-speech.sh [folder]
set -eu
here="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
to="${XDG_DATA_HOME:-$HOME/.local/share}/deskpilot-ai/speech"
[ ! -d "$here/speech" ] || to="$here/speech"
to="${1:-$to}"
mkdir -p "$to/voices" "$to/bin" "$to/lib" "$to/parakeet"
work="$(mktemp -d "$to/download.XXXXXX")"; trap 'rm -rf "$work"' EXIT
get() { # address, SHA-256, file
    echo "Getting ${1##*/}"
    curl -fL --retry 3 --progress-bar -o "$3" "$1"
    echo "$2  $3" | sha256sum -c --status || { echo "${1##*/} is damaged. Try again."; exit 1; }
}
model() {
    [ -s "$to/$1" ] && return
    get "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/$1" "$2" "$work/$1"; mv "$work/$1" "$to/$1"
}
voice() {
    if [ -s "$to/voices/$1/tokens.txt" ] && [ -d "$to/voices/$1/espeak-ng-data" ] && ls "$to/voices/$1/"*.onnx >/dev/null 2>&1; then
        return
    fi
    get "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/$2.tar.bz2" "$3" "$work/v.tbz"
    mkdir "$work/$1"; tar xjf "$work/v.tbz" -C "$work/$1" --strip-components=1
    # Half of a voice may be there. The new one takes its place, not a place inside it.
    [ ! -e "$to/voices/$1" ] || mv "$to/voices/$1" "$work/old-$1"
    mv "$work/$1" "$to/voices/$1"
}
if [ -f "$here/whisper-server" ]; then
    cp "$here/whisper-server" "$work/w"; chmod 755 "$work/w"; mv "$work/w" "$to/whisper-server"
fi
if [ ! -x "$to/parakeet/parakeet-server" ] || [ ! -s "$to/parakeet/LICENSE" ]; then
    get https://github.com/mudler/parakeet.cpp/releases/download/v0.6.1/parakeet-v0.6.1-bin-linux-cpu-x64.tar.gz \
        cce60d122ab72e1068cd0d164e54a21655a0b83f1b9c21befc20124f5a972c10 "$work/p.tgz"
    mkdir "$work/p"; tar xzf "$work/p.tgz" -C "$work/p"
    for f in LICENSE parakeet-server; do mv "$(find "$work/p" -name "$f" -type f | head -1)" "$to/parakeet/$f"; done
    chmod 755 "$to/parakeet/parakeet-server"
fi
if [ ! -s "$to/parakeet/tdt-0.6b-v2-q8_0.gguf" ]; then
    get https://huggingface.co/mudler/parakeet-cpp-gguf/resolve/main/tdt-0.6b-v2-q8_0.gguf \
        2027e2e1a4dc60ccdd8558f93b15e7c0db4ef8895b4e82e889f3a6275d8119c6 "$work/p.gguf"
    mv "$work/p.gguf" "$to/parakeet/tdt-0.6b-v2-q8_0.gguf"
fi
model ggml-base-q5_1.bin 422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898
model ggml-small.en-q5_1.bin bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30
if [ ! -x "$to/bin/sherpa-onnx-offline-tts-play-alsa" ] || [ ! -s "$to/lib/libonnxruntime.so" ]; then
    get https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.8/sherpa-onnx-v1.13.8-linux-x64-shared.tar.bz2 \
        c0bdb7907d3a74bba1d55d22bf4d9fa75586cf1530614ebe88a27b9118e015c4 "$work/s.tbz"
    mkdir "$work/s"; tar xjf "$work/s.tbz" -C "$work/s" --strip-components=1
    mv "$work/s/lib/libonnxruntime.so" "$to/lib/"
    mv "$work/s/bin/sherpa-onnx-offline-tts-play-alsa" "$to/bin/"
fi
voice kristin vits-piper-en_US-kristin-medium c2206f572df2956c50b1ae3367eebce3853c663e890cba8048cd62b1e4dbe6c7
voice norman vits-piper-en_US-norman-medium 1f32065d480abe9abc7c7f91442125d0b34c1cc065d1e600466cac408eabf3b8
[ -s "$to/voices/voice.txt" ] || echo kristin > "$to/voices/voice.txt"
# package.sh puts whisper-server in after this script, so it names a folder and hears nothing of it.
if [ $# -eq 0 ] && [ ! -x "$to/whisper-server" ]; then
    echo "Parakeet and the voices are ready in $to"
    echo "Whisper is not: the file whisper-server is missing. Unpack the DeskPilot package again and copy speech/whisper-server from it to $to"
    exit 1
fi
echo "Speech is ready in $to"
