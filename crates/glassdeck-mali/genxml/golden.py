"""Writes the golden values glassdeck-mali's tests check (tests/v7/golden.txt), using Mesa's own packing
macros. Run it after changing v7.xml, layout.py or generate.py:

curl -O https://archive.mesa3d.org/mesa-26.3.1.tar.xz
python -I crates/glassdeck-mali/genxml/golden.py mesa-26.3.1.tar.xz
cargo test -p glassdeck-mali

For a much bigger check, which isn't committed (the variable takes a full path):
python -I crates/glassdeck-mali/genxml/golden.py mesa-26.3.1.tar.xz --random 2000 --out <file>
GLASSDECK_MALI_GOLDEN=<file> cargo test --release -p glassdeck-mali --test v7

Mesa's scripts and code only run in a Docker container, without a network. Each case is packed with
Mesa's macros, then unpacked. It's "assert" if one of Mesa's asserts failed, and "lossy" if the values
didn't survive: our code has to refuse both.
"""

import argparse
import hashlib
import math
import random
import struct as binary
import subprocess
import sys
import tempfile
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))

from generate import CRATE, integer_bits  # noqa: E402
from layout import (  # noqa: E402
    LOD_TYPES,
    XML,
    Aggregate,
    Choice,
    Field,
    Layouts,
    LayoutError,
    Modifier,
    Struct,
    check,
    read_layouts,
    summary,
    zero_bits_value,
)

GOLDEN = CRATE / "tests" / "v7" / "golden.txt"

MESA = "mesa-26.3.1"
MESA_SHA256 = "4e4e438eac7b840a9383988cbb7c08dad8041da544b9319fc26d319fa7348961"

IMAGE = "glassdeck-genxml-golden"
DOCKERFILE = """
FROM debian:13
RUN apt-get update \\
 && apt-get install -y --no-install-recommends gcc libc6-dev python3 xz-utils \\
 && rm -rf /var/lib/apt/lists/*
"""
CONTAINER_SCRIPT = f"""
set -eu
mkdir /tmp/mesa
tar -xJf /mesa.tar.xz -C /tmp/mesa --strip-components=1 --no-same-owner \\
    {MESA}/include {MESA}/src/util {MESA}/src/compiler/libcl {MESA}/src/panfrost/genxml
genxml=/tmp/mesa/src/panfrost/genxml
cmp "$genxml/v7.xml" /v7.xml
python3 -I "$genxml/gen_pack.py" /v7.xml > /tmp/v7_pack.h
python3 -I /work/summary.py "$genxml/gen_pack.py" /v7.xml > /work/summary.txt
gcc -std=gnu11 -O1 -DHAVE_ENDIAN_H -Werror=implicit-function-declaration -I/work/include -I/tmp \\
    -I/tmp/mesa/include -I/tmp/mesa/src -I/tmp/mesa/src/panfrost \\
    /work/golden.c -o /tmp/golden -lm
/tmp/golden < /work/cases.txt > /work/golden.txt 2> /tmp/errors.txt
if [ -s /tmp/errors.txt ]; then cat /tmp/errors.txt >&2; exit 1; fi
"""

MESA_SUMMARY = """
import contextlib, io, runpy, sys
_, gen_pack, xml = sys.argv
sys.argv = [gen_pack, xml]
with contextlib.redirect_stdout(io.StringIO()):
    mesa = runpy.run_path(gen_pack)["p"]

def modifier(field):
    if field.modifier is None:
        return None
    kind, *argument = field.modifier
    return f"{kind}({argument[0]})" if argument else kind

for name, struct in mesa.structs.items():
    print(f"struct|{name}|{struct.get_length()}|{struct.align}")
    for f in struct.fields:
        print(f"field|{name}|{f.human_name}|{f.start}|{f.end}|{f.type}|{modifier(f)}")
for name, aggregate in mesa.aggregates.items():
    print(f"aggregate|{name}|{aggregate.get_size()}|{aggregate.align}")
    for s in aggregate.sections:
        print(f"section|{name}|{s.human_name}|{s.offset}|{s.type.label}")
"""

ASSERT_H = """
extern int assert_failed;
#undef assert
#define assert(condition) ((condition) ? (void)0 : (void)(assert_failed = 1))
#undef static_assert
#define static_assert _Static_assert
"""

C_START = """
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int assert_failed;

#include "v7_pack.h"

enum { MAX_VALUES = 4096 };
static uint64_t values[MAX_VALUES];
static unsigned value_count, next_value;
static bool comparing, lossy;

static uint64_t next(void) {
    if (next_value >= value_count) {
        fprintf(stderr, "a case has too few values\\n");
        exit(1);
    }
    return values[next_value++];
}

static float next_float(void) {
    uint32_t bits = next();
    float value;
    memcpy(&value, &bits, sizeof value);
    return value;
}

#define UINT(place) do { \\
    uint64_t value = next(); \\
    if (!comparing) (place) = value; \\
    if ((uint64_t)(place) != value) lossy = true; \\
} while (0)

#define INT(place) do { \\
    int64_t value = (int64_t)next(); \\
    if (!comparing) (place) = value; \\
    if ((int64_t)(place) != value) lossy = true; \\
} while (0)

#define FLOAT(place) do { \\
    float value = next_float(); \\
    if (!comparing) (place) = value; \\
    if (memcmp(&(place), &value, sizeof value) != 0) lossy = true; \\
} while (0)

#define LOD(place) do { \\
    float value = next_float(); \\
    if (!comparing) (place) = value; \\
    else if (!((place) == value)) lossy = true; \\
} while (0)

#define TAG(place, value) do { \\
    if (!comparing) (place) = (value); \\
    else if ((place) != (value)) lossy = true; \\
} while (0)

static void start(bool compare) {
    comparing = compare;
    next_value = 0;
}

static bool rejected(void) {
    if (assert_failed) printf("assert");
    return assert_failed;
}

static void finish(const void *packed, size_t size) {
    if (next_value != value_count) {
        fprintf(stderr, "a case has too many values\\n");
        exit(1);
    }
    if (lossy) {
        printf("lossy");
        return;
    }
    for (size_t i = 0; i < size / 4; i++) {
        uint32_t word;
        memcpy(&word, (const char *)packed + i * 4, sizeof word);
        printf(i ? " %x" : "%x", word);
    }
}
"""

C_MAIN = """
int main(void) {
    print_facts();
    static char line[1 << 16];
    while (fgets(line, sizeof line, stdin)) {
        char *end = strchr(line, '\\n');
        char *tab = strchr(line, '\\t');
        if (!end || !tab) {
            fprintf(stderr, "bad line: %s\\n", line);
            return 1;
        }
        *end = 0;
        printf("%s\\t", line);
        *tab = 0;
        value_count = 0;
        for (char *text = strtok(tab + 1, " "); text; text = strtok(NULL, " ")) {
            if (value_count == MAX_VALUES) return 1;
            values[value_count++] = strtoull(text, NULL, 16);
        }
        assert_failed = 0;
        lossy = false;
        pack_case(line);
        printf("\\n");
    }
    return ferror(stdin) || fflush(stdout) ? 1 : 0;
}
"""


def c_name(name: str) -> str:
    """As gen_pack.py's safe_name."""
    for separator in " /-":
        name = name.replace(separator, "_")
    name = "".join(character for character in name if character not in "[]():.,=>#&%*\"+'")
    return name if name[0].isalpha() else "_" + name


def c_type(name: str) -> str:
    return "MALI_" + c_name(name).upper()


def c_field(name: str) -> str:
    return c_name(name).lower()


def c_enum_value(enum: str, value: str) -> str:
    prefix = "mali" if enum == "Format" else "mali_" + c_name(enum)
    return c_name(f"{prefix}_{value}").upper()


def emit_neutral_field(layouts: Layouts, field: Field) -> str:
    place = f"v->{c_field(field.name)}"
    if field.type in layouts.structs:
        return f"neutral_{c_type(field.type)}(&{place});"
    return f"{place} = {zero_bits_value(field)};"


def emit_visit_field(layouts: Layouts, field: Field, mode: str) -> str:
    place = f"v->{c_field(field.name)}"
    if field.type in layouts.structs:
        return f"{mode}_{c_type(field.type)}(&{place});"
    if field.type in LOD_TYPES:
        return f"LOD({place});"
    macro = {"int": "INT", "float": "FLOAT"}.get(field.type, "UINT")
    return f"{macro}({place});"


def emit_visit_choice(layouts: Layouts, struct: Struct, mode: str) -> str:
    choice = struct.choice
    chosen = {name for names in choice.variants.values() for name in names}
    inner = "full" if mode == "full" else "default"
    cases = []
    for i, (variant, names) in enumerate(choice.variants.items()):
        body = ""
        if choice.tag:
            tag = struct.fields[choice.tag]
            body += f"TAG(v->{c_field(tag.name)}, {c_enum_value(tag.type, variant)});"
        others = (struct.fields[name] for name in struct.fields if name in chosen - set(names))
        neutral = "".join(emit_neutral_field(layouts, field) for field in others)
        body += f"if (!comparing) {{ {neutral} }}"
        body += "".join(emit_visit_field(layouts, struct.fields[name], inner) for name in names)
        cases.append(f"case {i}: {body} break;")
    return f"switch (next()) {{ {' '.join(cases)} default: exit(1); }}"


def emit_visit(layouts: Layouts, struct: Struct, mode: str) -> str:
    body = ""
    for member in layouts.reads(struct, mode):
        if isinstance(member, Choice):
            body += emit_visit_choice(layouts, struct, mode)
        else:
            body += emit_visit_field(layouts, member, mode)
    name = c_type(struct.name)
    return f"static void {mode}_{name}(struct {name} *v) {{ {body} }}\n"


def emit_start_value(struct: Struct, mode: str, name: str) -> str:
    kind = c_type(struct.name)
    if mode == "full":
        return f"struct {kind} {name}; neutral_{kind}(&{name});"
    return f"struct {kind} {name} = {{ {kind}_header }};"


def emit_pack_struct(struct: Struct, mode: str) -> str:
    kind = c_type(struct.name)
    return (
        f"static void pack_{mode}_{kind}(void) {{"
        f"{emit_start_value(struct, mode, 'v')}"
        f"start(false); {mode}_{kind}(&v);"
        f"{kind}_PACKED_T packed; {kind}_pack(&packed, &v);"
        "if (rejected()) return;"
        f"struct {kind} u; memset(&u, 0, sizeof u); {kind}_unpack(&packed, &u);"
        f"start(true); {mode}_{kind}(&u); finish(&packed, sizeof packed); }}\n"
    )


def emit_pack_aggregate(aggregate: Aggregate, mode: str) -> str:
    kind = c_type(aggregate.name)
    body = f"{kind}_PACKED_T packed; memset(&packed, 0, sizeof packed);"
    for compare in (False, True):
        body += f"start({str(compare).lower()});"
        for section in aggregate.sections:
            name, struct = c_name(section.name).upper(), c_type(section.struct.name)
            prefix = f"{kind}_SECTION_{name}"
            visit = f"{mode}_{struct}(&v);"
            if compare:
                body += f"{{ {prefix}_TYPE v; memset(&v, 0, sizeof v);"
                body += f"{prefix}_unpack(&packed.{name}, &v); {visit} }}"
            else:
                body += f"{{ {emit_start_value(section.struct, mode, 'v')} {visit}"
                body += f"{prefix}_pack(&packed.{name}, &v); }}"
        if not compare:
            body += "if (rejected()) return;"
    return (
        f"static void pack_{mode}_{kind}(void) {{ {body} finish(&packed, sizeof packed); }}\n"
    )


def emit_facts(layouts: Layouts) -> str:
    text = "static void print_facts(void) {\n"

    def fact(name: str, value: str) -> str:
        return f'printf("fact\\t%s\\t%llu\\n", "{name}", (unsigned long long)({value}));\n'

    packable = [s for s in layouts.structs.values() if s.packable and s.fields]
    for layout in [*packable, *layouts.aggregates.values()]:
        kind = c_type(layout.name)
        text += fact(f"size|{layout.name}", f"{kind}_LENGTH")
        text += f"#ifdef {kind}_ALIGN\n{fact(f'align|{layout.name}', f'{kind}_ALIGN')}"
        text += f"#else\n{fact(f'align|{layout.name}', '0')}#endif\n"
    for aggregate in layouts.aggregates.values():
        for section in aggregate.sections:
            value = f"{c_type(aggregate.name)}_SECTION_{c_name(section.name).upper()}_OFFSET"
            text += fact(f"offset|{aggregate.name}|{section.name}", value)
    for struct in layouts.structs.values():
        for field in struct.fields.values():
            for name in field.named_values:
                value = c_name("_".join(filter(None, [field.prefix, name]))).upper()
                text += fact(f"constant|{struct.name}|{field.name}|{name}", value)
    for enum in layouts.enums.values():
        for name in enum.values:
            text += fact(f"enum|{enum.name}|{name}", c_enum_value(enum.name, name))
    return text + "}\n"


def emit_c(layouts: Layouts) -> str:
    parts = [C_START]
    for struct in layouts.structs.values():
        kind = c_type(struct.name)
        fields = "".join(emit_neutral_field(layouts, f) for f in struct.fields.values())
        parts.append(
            f"static void neutral_{kind}(struct {kind} *v) {{"
            f" memset(v, 0, sizeof *v); {fields} }}\n"
        )
        parts += [emit_visit(layouts, struct, mode) for mode in layouts.modes(struct)]

    dispatch = "static void pack_case(const char *name) {\n"
    for layout in packed_layouts(layouts):
        for mode in layouts.modes(layout):
            if isinstance(layout, Struct):
                parts.append(emit_pack_struct(layout, mode))
            else:
                parts.append(emit_pack_aggregate(layout, mode))
            dispatch += f'if (!strcmp(name, "{mode}|{layout.name}"))'
            dispatch += f" return pack_{mode}_{c_type(layout.name)}();\n"
    dispatch += 'fprintf(stderr, "unknown case %s\\n", name); exit(1); }\n'
    return "".join([*parts, dispatch, emit_facts(layouts), C_MAIN])


def packed_layouts(layouts: Layouts) -> list[Struct | Aggregate]:
    structs = [s for s in layouts.structs.values() if s.packable and s.fields]
    return [*structs, *layouts.aggregates.values()]


def float_bits(value: float) -> int:
    return binary.unpack("<I", binary.pack("<f", value))[0]


def is_signed(field: Field) -> bool:
    return field.type in ("int", "slod")


def encoded_range(field: Field) -> tuple[int, int]:
    """What the field's bits can hold, before any modifier or fixed-point conversion."""
    if is_signed(field):
        return -(1 << (field.size - 1)), (1 << (field.size - 1)) - 1
    return 0, (1 << field.size) - 1


def integer_values(field: Field) -> tuple[list[int], list[int]]:
    """Values that fit (edges and single bits), and values that don't but that Rust's type allows."""
    low, high = encoded_range(field)
    encoded = [low, high, *(1 << i for i in range(high.bit_length())), high // 3]
    match field.modifier:
        case None:
            good, bad = encoded, [high + 1]
        case Modifier("minus", by):
            good = [value + by for value in encoded]
            bad = [by - 1, high + by + 1]
        case Modifier("shr", by):
            good = [value << by for value in encoded]
            bad = [1, (1 << by) - 1, (high << by) | 1, (high + 1) << by]
        case Modifier("align", by):
            good = [value // by * by for value in encoded]
            bad = [1, by - 1, by + 1, high, high - by + 2]
        case Modifier("log2"):
            good = [1 << i for i in range(min(high, 31) + 1)]
            bad = [0, 3, 6, (1 << 32) - 1] + ([1 << (high + 1)] if high < 31 else [])
        case other:
            raise LayoutError(f"no values for {other}")
    limit = 1 << integer_bits(field)
    good = [value for value in good if low <= value < limit]
    return good, [value for value in bad if 0 <= value < limit]


def padded_values() -> tuple[list[int], list[int]]:
    good = [odd << shift for odd in range(1, 16, 2) for shift in range(31)]
    good = [value for value in good if value < 1 << 32]
    return good, [0, 17, 19 << 4, 33, 1 << 31, (1 << 31) | (1 << 27), (1 << 32) - 1]


def lod_values(field: Field) -> tuple[list[int], list[int]]:
    low, high = encoded_range(field)
    good = [low, high, 0, 1, 255, 256, *(1 << i for i in range(field.size - 1)), -1]
    good = [value / 256 for value in good if low <= value <= high]
    bad = [(high + 1) / 256, (low - 1) / 256, 1 / 512, 3 / 1024, 1e30, math.inf, -math.inf]
    bad += [math.nan, 0.1]
    return [float_bits(v) for v in [*good, -0.0]], [float_bits(v) for v in bad]


def leaf_values(layouts: Layouts, struct: Struct, field: Field) -> tuple[list[int], list[int]]:
    """Raw values our code has to pack, then ones that Rust's types allow but don't fit. The first
    one that fits packs as 0 if any does."""
    if field.type in layouts.enums:
        values = sorted(layouts.enums[field.type].values.values())
        return [0, *values] if layouts.is_optional(struct, field) else values, []
    match field.type:
        case "bool":
            return [0, 1], []
        case "float":
            floats = [0.0, -0.0, 1.0, -1.5, math.inf, -math.inf, math.nan, 1e-40, 3.4e38]
            return [float_bits(value) for value in floats], []
        case "Pixel Format":
            formats = layouts.enums["Format"].values.values()
            orders = layouts.enums["RGB Component Order"].values.values()
            values = [f << 12 | min(orders) for f in formats]
            values += [min(formats) << 12 | order for order in orders]
            return [*values, 1 << 20 | max(formats) << 12 | max(orders)], []
        case "Component Swizzle":
            channels = sorted(layouts.enums["Channel"].values.values())
            return [c << shift for shift in (0, 3, 6, 9) for c in channels] + [0o5432, 0o3210], []
        case "padded":
            return padded_values()
        case "ulod" | "slod":
            good, bad = lod_values(field)
            return [float_bits(0.0), *good], bad
        case "int":
            good, _ = integer_values(field)
            return [0, *(value & ((1 << 64) - 1) for value in [*good, -1])], []
    good, bad = integer_values(field)
    return [zero_bits_value(field), *good], bad


def random_leaf(layouts: Layouts, struct: Struct, field: Field, rng: random.Random) -> int:
    good, _ = leaf_values(layouts, struct, field)
    if field.type == "Pixel Format":
        pixel_format = rng.choice([*layouts.enums["Format"].values.values()])
        order = rng.choice([*layouts.enums["RGB Component Order"].values.values()])
        return rng.getrandbits(1) << 20 | pixel_format << 12 | order
    if field.type == "Component Swizzle":
        channels = [*layouts.enums["Channel"].values.values()]
        return sum(rng.choice(channels) << shift for shift in (0, 3, 6, 9))
    if field.type in layouts.enums or field.type == "padded" or rng.random() < 0.3:
        return rng.choice(good)
    low, high = encoded_range(field)
    encoded = rng.randint(low, high)
    match field.type:
        case "bool":
            return encoded
        case "float":
            return float_bits(rng.uniform(-1e6, 1e6))
        case "ulod" | "slod":
            return float_bits(encoded / 256)
        case "int":
            return encoded & ((1 << 64) - 1)
    match field.modifier:
        case Modifier("minus", by):
            return min(encoded + by, (1 << integer_bits(field)) - 1)
        case Modifier("shr", by):
            return encoded << by
        case Modifier("align", by):
            return encoded // by * by
        case Modifier("log2"):
            return 1 << rng.randint(0, min(high, 31))
    return encoded


Path_ = tuple[str, ...]


@dataclass(frozen=True)
class RandomPicker:
    layouts: Layouts
    rng: random.Random

    def variant(self, path: Path_, choice: Choice) -> int:
        return self.rng.randrange(len(choice.variants))

    def leaf(self, path: Path_, struct: Struct, field: Field) -> int:
        return random_leaf(self.layouts, struct, field, self.rng)


@dataclass(frozen=True)
class OneLeafPicker:
    """Everything packs as 0, or close to it, except one leaf."""

    layouts: Layouts
    target: Path_
    value: int
    variants: dict[Path_, int]

    def variant(self, path: Path_, choice: Choice) -> int:
        return self.variants.get(path, 0)

    def leaf(self, path: Path_, struct: Struct, field: Field) -> int:
        if path == self.target:
            return self.value
        return leaf_values(self.layouts, struct, field)[0][0]


def build_values(layouts: Layouts, struct: Struct, mode: str, picker, path: Path_) -> list[int]:
    values: list[int] = []
    inner = "full" if mode == "full" else "default"

    def add(field: Field) -> None:
        here = (*path, field.name)
        if field.type in layouts.structs:
            values.extend(build_values(layouts, layouts.structs[field.type], inner, picker, here))
        else:
            values.append(picker.leaf(here, struct, field))

    for member in layouts.reads(struct, mode):
        if isinstance(member, Field):
            add(member)
            continue
        variant = picker.variant(path, member)
        values.append(variant)
        for name in list(member.variants.values())[variant]:
            add(struct.fields[name])
    return values


def leaves(
    layouts: Layouts, struct: Struct, path: Path_, variants: dict[Path_, int]
) -> Iterator[tuple[Path_, Struct, Field, dict[Path_, int]]]:
    """Every leaf, in every variant it's in, with the variants that reach it."""

    def below(field: Field, variants: dict[Path_, int]):
        here = (*path, field.name)
        if field.type in layouts.structs:
            yield from leaves(layouts, layouts.structs[field.type], here, variants)
        else:
            yield here, struct, field, variants

    for member in struct.members:
        if isinstance(member, Field):
            yield from below(member, variants)
            continue
        for i, names in enumerate(member.variants.values()):
            for name in names:
                yield from below(struct.fields[name], {**variants, path: i})


def make_cases(layouts: Layouts, random_count: int, seed: int) -> list[str]:
    cases: dict[str, None] = {}
    for layout in packed_layouts(layouts):
        if isinstance(layout, Struct):
            parts = [((), layout)]
        else:
            parts = [((section.name,), section.struct) for section in layout.sections]

        def add(mode: str, picker) -> None:
            values = []
            for path, struct in parts:
                values += build_values(layouts, struct, mode, picker, path)
            text = " ".join(f"{value:x}" for value in values)
            cases[f"{mode}|{layout.name}\t{text}"] = None

        if isinstance(layout, Struct):
            for path, struct, field, variants in leaves(layouts, layout, (), {}):
                good, bad = leaf_values(layouts, struct, field)
                largest = max(good)
                for value in [largest, *bad] if random_count < 100 else [*good, *bad]:
                    add("full", OneLeafPicker(layouts, path, value, variants))
        rng = random.Random(f"{seed}:{layout.name}")
        for mode in layouts.modes(layout):
            if isinstance(layout, Struct) and layout.choice:
                for i in range(len(layout.choice.variants)):
                    add(mode, OneLeafPicker(layouts, (), 0, {(): i}))
            for _ in range(random_count):
                add(mode, RandomPicker(layouts, rng))
    return list(cases)


def run_mesa(tarball: Path, layouts: Layouts, cases: list[str]) -> str:
    build = ["docker", "build", "--quiet", "--tag", IMAGE, "-"]
    subprocess.run(build, input=DOCKERFILE.encode(), check=True, stdout=subprocess.DEVNULL)
    with tempfile.TemporaryDirectory(prefix="glassdeck-genxml-") as folder:
        work = Path(folder)
        (work / "include").mkdir()
        files = {
            "include/assert.h": ASSERT_H,
            "summary.py": MESA_SUMMARY,
            "golden.c": emit_c(layouts),
            "cases.txt": "".join(f"{case}\n" for case in cases),
        }
        for name, text in files.items():
            (work / name).write_text(text, encoding="utf-8", newline="\n")
        command = ["docker", "run", "--rm", "--network=none", "--cpus=4", "--memory=4g"]
        command += ["--cap-drop=ALL", "--security-opt=no-new-privileges", "--read-only"]
        command += ["--tmpfs=/tmp:exec,size=1g"]
        for source, target in {tarball: "/mesa.tar.xz", XML: "/v7.xml"}.items():
            command += ["--mount", f"type=bind,source={source},target={target},readonly"]
        command += ["--mount", f"type=bind,source={work},target=/work"]
        subprocess.run([*command, IMAGE, "sh", "-c", CONTAINER_SCRIPT], check=True)

        theirs = (work / "summary.txt").read_text(encoding="utf-8").splitlines()
        differences = set(theirs) ^ set(summary(layouts))
        check(not differences, f"Mesa reads v7.xml differently: {sorted(differences)}")
        print(f"Mesa's parser agrees on all {len(theirs)} structs, fields and sections")
        return (work / "golden.txt").read_text(encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mesa", type=Path, help=f"{MESA}.tar.xz")
    parser.add_argument("--random", type=int, default=6, help="random cases per type and mode")
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--out", type=Path, default=GOLDEN)
    args = parser.parse_args()

    digest = hashlib.sha256(args.mesa.read_bytes()).hexdigest()
    check(digest == MESA_SHA256, f"{args.mesa} has SHA-256 {digest}, not {MESA_SHA256}")
    layouts = read_layouts()
    cases = make_cases(layouts, args.random, args.seed)
    golden = run_mesa(args.mesa.resolve(), layouts, cases)
    results = [line.split("\t")[2] for line in golden.splitlines() if not line.startswith("fact")]
    check(len(results) == len(cases), f"Mesa answered {len(results)} of {len(cases)} cases")
    args.out.write_text(golden, encoding="utf-8", newline="\n")
    asserts, lossy = results.count("assert"), results.count("lossy")
    packed = len(cases) - asserts - lossy
    print(f"wrote {args.out}: {packed} packed, {asserts} assert, {lossy} lossy")


if __name__ == "__main__":
    main()
