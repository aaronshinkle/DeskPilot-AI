#!/usr/bin/env bash
# Makes DeskPilotAI-<version>-linux-x64.tar.gz in a new folder. Usage: linux/package.sh "<new folder>"
# SPEECH=<the folder "speech" of an unpacked older package> takes the speech files from there.
set -eu
out="$1"; [ ! -e "$out" ] || { echo "$out already exists"; exit 1; }
cd "$(dirname "$0")/.."
version=$(tr -d '\r\n' < linux/VERSION)
# Where linux/build.sh puts it
bin=target/linux/x86_64-unknown-linux-gnu/release/deskpilot
name="DeskPilotAI-$version-linux-x64"
# On the same disk as the result, because it is large.
stage=$(mktemp -d "$(dirname "$out")/.package.XXXXXX"); trap 'rm -rf "$stage"' EXIT
d="$stage/$name"; mkdir -p "$d"
cp "$bin" "$d/deskpilot"
cp linux/make-icons.sh linux/deskpilot-ai.png linux/try-deskpilot.sh linux/first-task.txt linux/default-config.toml linux/README.txt linux/DEBUGGING.md linux/VERSION LICENSE-MIT LICENSE-APACHE NOTICE "$d/"
# Built from whisper.cpp v1.9.6 with linux/build-whisper.sh. MIT licence beside it.
cp linux/get-speech.sh "$d/"
# Everything for speech goes along, so nobody has to download anything after unpacking.
if [ -n "${SPEECH:-}" ]; then
    cp -r "$SPEECH" "$d/speech"
else
    linux/get-speech.sh "$PWD/target/speech"
    cp -r target/speech "$d/speech"
    cp target/whisper/whisper-server "$d/speech/"; cp target/whisper/LICENSE "$d/speech/whisper-LICENSE.txt"
fi
cp linux/SPEECH-LICENSES.txt "$d/speech/LICENSES.txt"
for f in parakeet/parakeet-server parakeet/tdt-0.6b-v2-q8_0.gguf parakeet/LICENSE whisper-server ggml-base-q5_1.bin \
    ggml-small.en-q5_1.bin bin/sherpa-onnx-offline-tts-play-alsa lib/libonnxruntime.so voices/kristin/tokens.txt \
    voices/norman/tokens.txt voices/voice.txt; do
    [ -s "$d/speech/$f" ] || { echo "speech/$f is missing"; exit 1; }
done
cp -r THIRD_PARTY_LICENSES "$d/"
[ "$(head -c4 "$d/deskpilot" | od -An -c | tr -d ' ')" = 177ELF ] || { echo "not a Linux program"; exit 1; }
me="${USERNAME:-${USER:-$(id -un)}}"
if grep -rqaiE --exclude='*.gguf' --exclude='ggml-*' --exclude='*.onnx' "(Users|home).$me\b|sk-or-v1-[A-Za-z0-9]{20}|sk-ant-[A-Za-z0-9]{10}" "$d"; then echo "user folder name or key found"; exit 1; fi
if grep -lr $'\r' "$d"/*.sh "$d"/*.toml "$d"/first-task.txt "$d"/VERSION; then echo "Windows line endings"; exit 1; fi
mkdir -p "$out"
# Windows does not know which files may be started, so they are named here.
start=(deskpilot try-deskpilot.sh get-speech.sh make-icons.sh speech/whisper-server speech/parakeet/parakeet-server
    speech/bin/sherpa-onnx-offline-tts-play-alsa)
start=("${start[@]/#/$name/}")
tar -C "$stage" --owner=0 --group=0 --mode='u=rwX,go=rX' "${start[@]/#/--exclude=}" -cf "$stage/p.tar" "$name"
tar -C "$stage" --owner=0 --group=0 --mode=0755 -rf "$stage/p.tar" "${start[@]}"
gzip -6c "$stage/p.tar" > "$out/$name.tar.gz"
cp linux/README.txt "$out/README.txt"
(cd "$out" && sha256sum "$name.tar.gz" > SHA256SUMS.txt)
ls -la "$out"
