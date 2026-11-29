#!/bin/sh
# Compiles every .slang file in SOURCES into OUT. Runs in the container: run.sh starts it.
# Warning 41012 is Slang widening its profile. glassdeck-shaderc checks the capabilities itself.
set -eu
sources=$1
out=$2
spirv=$(mktemp -d)

for source in "$sources"/*.slang; do
  name=$(basename "$source" .slang)
  for entry in vertexMain:vertex fragmentMain:fragment; do
    slangc "$source" -entry "${entry%:*}" -stage "${entry#*:}" \
      -target spirv -profile spirv_1_5 -fvk-use-entrypoint-name -fvk-use-scalar-layout \
      -warnings-as-errors all -warnings-disable 41012 -o "$spirv/$name.${entry#*:}.spv"
  done
  glassdeck-shaderc \
    --vertex "$spirv/$name.vertex.spv:vertexMain" \
    --fragment "$spirv/$name.fragment.spv:fragmentMain" \
    --out "$out/$name"
done
