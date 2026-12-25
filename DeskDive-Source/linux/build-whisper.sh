#!/usr/bin/env bash
# Builds the local speech server into target/whisper. Needs cmake and a C++ compiler, or CMAKE=<path>.
# For processors with AVX2 (since about 2013).
set -eu
cd "$(dirname "$0")/.."; out="$PWD/target/whisper"; mkdir -p "$out"
src="${1:-}"
if [ -z "$src" ]; then
    src="$out/src"; mkdir -p "$src"
    curl -fL https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v1.9.6.tar.gz | tar xz -C "$src" --strip-components=1
fi
"${CMAKE:-cmake}" -S "$src" -B "$src/build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF \
    -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON -DGGML_OPENMP=OFF -DWHISPER_BUILD_TESTS=OFF \
    -DCMAKE_EXE_LINKER_FLAGS="-static-libstdc++ -static-libgcc" \
    -DCMAKE_C_FLAGS="-ffile-prefix-map=$src=." -DCMAKE_CXX_FLAGS="-ffile-prefix-map=$src=."
"${CMAKE:-cmake}" --build "$src/build" -j "${JOBS:-4}" --target whisper-server
cp "$src/build/bin/whisper-server" "$src/LICENSE" "$out/"; strip "$out/whisper-server"
