#!/bin/sh
# Compiles every NAME.vertex.spv and NAME.fragment.spv pair in SPIRV into OUT. Runs in the container:
# run.sh makes the SPIR-V and starts it.
set -eu
spirv=$1
out=$2

for vertex in "$spirv"/*.vertex.spv; do
  name=$(basename "$vertex" .vertex.spv)
  glassdeck-shaderc \
    --vertex "$vertex:vertexMain" \
    --fragment "$spirv/$name.fragment.spv:fragmentMain" \
    --out "$out/$name"
done
