"""Writes where a SPIR-V module's structs keep their fields, a line each, for Rust tests to check.

python -I native/glassdeck-shaderc/layout.py <module.spv> <struct> ...

Offsets come from the SPIR-V, because that's what Mesa compiles, and slangc's own reflection doesn't
follow pointers. Then comes each struct's size, or `-` if the module has no pointer to one.
"""

import struct
import sys
from pathlib import Path

MAGIC = 0x07230203
OP_NAME, OP_MEMBER_NAME = 5, 6
OP_TYPE_POINTER = 32
OP_DECORATE, OP_MEMBER_DECORATE = 71, 72
OFFSET, ARRAY_STRIDE = 35, 6


def text(words: tuple[int, ...]) -> str:
    return struct.pack(f"<{len(words)}I", *words).split(b"\0", 1)[0].decode()


def main() -> None:
    sys.stdout.reconfigure(newline="\n")
    module, *wanted = sys.argv[1:]
    data = Path(module).read_bytes()
    words = struct.unpack(f"<{len(data) // 4}I", data)
    if words[0] != MAGIC:
        raise SystemExit(f"{module} isn't little-endian SPIR-V")

    names, members, offsets, strides, pointees = {}, {}, {}, {}, {}
    at = 5
    while at < len(words):
        count, op = words[at] >> 16, words[at] & 0xFFFF
        args = words[at + 1 : at + count]
        if op == OP_NAME:
            names[args[0]] = text(args[1:])
        elif op == OP_MEMBER_NAME:
            members[args[0], args[1]] = text(args[2:])
        elif op == OP_MEMBER_DECORATE and args[2] == OFFSET:
            offsets[args[0], args[1]] = args[3]
        elif op == OP_DECORATE and args[1] == ARRAY_STRIDE:
            strides[args[0]] = args[2]
        elif op == OP_TYPE_POINTER:
            pointees[args[0]] = args[2]
        at += count

    for name in wanted:
        laid_out = [
            i
            for i, n in names.items()
            if n.removesuffix("_std430").removesuffix("_scalar").removesuffix("_natural") == name
            and (i, 0) in offsets
        ]
        if len(laid_out) != 1:
            raise SystemExit(f"{module} has {len(laid_out)} laid out structs called {name}")
        fields = sorted(m for i, m in offsets if i == laid_out[0])
        for field in fields:
            print(f"{name}.{members[laid_out[0], field]} {offsets[laid_out[0], field]}")
        sizes = {strides[p] for p, target in pointees.items() if target == laid_out[0] and p in strides}
        if len(sizes) > 1:
            raise SystemExit(f"{module} has {name}s of different sizes: {sorted(sizes)}")
        print(f"{name} {sizes.pop() if sizes else '-'}")


if __name__ == "__main__":
    main()
