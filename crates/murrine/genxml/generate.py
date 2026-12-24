"""Writes murrine's descriptor packing code (src/v7.rs), and what its tests use to read golden
values (tests/v7/readers.rs), from Mesa's v7.xml.

python -I crates/murrine/genxml/generate.py [--check]
--check changes nothing, and fails if either file is out of date. Needs rustfmt. After a change here,
regenerate tests/v7/golden.txt too: see golden.py.
"""

import argparse
import math
import re
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))

from layout import (  # noqa: E402
    INTEGER_TYPES,
    LOD_TYPES,
    Aggregate,
    Choice,
    Enum,
    Field,
    Layouts,
    LayoutError,
    Modifier,
    Struct,
    check,
    read_layouts,
)

CRATE = Path(__file__).parent.parent
DESCRIPTORS = CRATE / "src" / "v7.rs"
READERS = CRATE / "tests" / "v7" / "readers.rs"

KEYWORDS = {"type"}
# clippy's limit is 100 lines a function, and rustfmt gives each value its own.
LONG_ENUM = 95
LONG_TABLE = '#[expect(clippy::too_many_lines, reason = "a table, with a line for each entry")]\n'
DERIVES = "Clone, Copy, Debug, PartialEq"


def camel(name: str) -> str:
    parts = re.findall(r"[A-Za-z]+|[0-9]+|[^A-Za-z0-9]+", name)
    text = ""
    for i, part in enumerate(parts):
        if part.isalnum():
            text += part.capitalize()
        elif text and text[-1].isdigit() and i + 1 < len(parts) and parts[i + 1].isdigit():
            text += "_"
    return text if text[0].isalpha() else "_" + text


def snake(name: str) -> str:
    text = re.sub(r"[^A-Za-z0-9]+", "_", name).strip("_").lower()
    check(text[0].isalpha(), f"{name!r} can't be a Rust field")
    return f"r#{text}" if text in KEYWORDS else text


def constant(*names: str) -> str:
    return "_".join(snake(name).removeprefix("r#") for name in names).upper()


def check_distinct(names, where: str) -> None:
    names = list(names)
    repeated = {name for name in names if names.count(name) > 1}
    check(not repeated, f"{where} would repeat {sorted(repeated)}")


def integer_bits(field: Field) -> int:
    shift = field.modifier.argument if field.modifier and field.modifier.kind == "shr" else 0
    return 64 if field.type == "address" or field.size + shift > 32 else 32


def rust_type(layouts: Layouts, struct: Struct, field: Field) -> str:
    if field.type in layouts.structs:
        return camel(field.type)
    if field.type in layouts.enums:
        name = camel(field.type)
        return f"Option<{name}>" if layouts.is_optional(struct, field) else name
    if field.type in INTEGER_TYPES:
        return f"u{integer_bits(field)}"
    if field.type in LOD_TYPES:
        return "f32"
    return {
        "bool": "bool",
        "float": "f32",
        "uint/float": "u32",
        "padded": "u32",
        "int": "i32",
        "Pixel Format": "PixelFormat",
        "Component Swizzle": "[Channel; 4]",
    }[field.type]


def member_name(member: Field | Choice) -> str:
    return snake(member.field if isinstance(member, Choice) else member.name)


def member_type(layouts: Layouts, struct: Struct, member: Field | Choice) -> str:
    if isinstance(member, Choice):
        return camel(member.type)
    return rust_type(layouts, struct, member)


def rust_float(value: float) -> str:
    if math.isinf(value):
        return "f32::INFINITY" if value > 0 else "f32::NEG_INFINITY"
    return repr(value)


def zero_value(layouts: Layouts, struct: Struct, member: Field | Choice) -> str:
    """What the Rust type defaults to."""
    if isinstance(member, Field):
        if member.type in layouts.enums:
            if layouts.is_optional(struct, member):
                return "None"
            zero = layouts.enums[member.type].zero
            return f"{camel(member.type)}::{camel(zero)}" if zero else ""
        if member.type == "bool":
            return "false"
        if member.type in LOD_TYPES or member.type == "float":
            return "0.0"
        if member.type not in layouts.structs:
            return "0"
    return f"{member_type(layouts, struct, member)}::default()"


def default_value(layouts: Layouts, struct: Struct, member: Field | Choice) -> str:
    if isinstance(member, Choice) or member.default is None:
        return zero_value(layouts, struct, member)
    value = member.default
    if member.type in layouts.enums:
        return f"{camel(member.type)}::{camel(value)}"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, float):
        return rust_float(value)
    named = next((name for name, v in member.named_values.items() if v == value), None)
    return f"Self::{constant(member.name, named)}" if named else str(value)


def emit_enum(enum: Enum) -> str:
    check_distinct(map(camel, enum.values), enum.name)
    derives = f"{DERIVES}, Eq" + (", Default" if enum.zero else "")
    variants = []
    for name, value in enum.values.items():
        variants.append(("#[default] " if value == 0 else "") + f"{camel(name)} = {value},")
    return (
        f"#[derive({derives})]\n#[repr(u32)]\n"
        f"pub enum {camel(enum.name)} {{ {' '.join(variants)} }}\n"
    )


def emit_size(size: int, align: int | None) -> str:
    text = f"pub const SIZE: usize = {size};\n"
    return text + (f"pub const ALIGN: usize = {align};\n" if align else "")


def emit_pack(size: int) -> str:
    return (
        f"pub fn pack(&self) -> Result<[u32; {size // 4}], PackError> {{"
        " pack(|bits| self.write(bits)) }\n"
    )


def emit_write(layouts: Layouts, struct: Struct, field: Field, value: str) -> str:
    if field.type in layouts.structs:
        target = f"&mut bits.at({field.start})" if field.start else "bits"
        return f"{value}.write({target})?;"

    place = f'"{struct.name}: {field.name}", {field.start}, {field.size}'
    encoded = None
    if field.type in layouts.enums:
        if layouts.is_optional(struct, field):
            value = f"{value}.map_or(0, |value| value as u32)"
        else:
            value = f"{value} as u32"
    elif field.type == "float":
        value = f"{value}.to_bits()"
    elif field.type == "Pixel Format":
        value = f"{value}.bits()"
    elif field.type == "Component Swizzle":
        value = f"swizzle({value})"
    elif field.type == "padded":
        encoded = f"padded({value})"
    elif field.type == "int":
        encoded = f"signed({value}, {field.size})"
    elif field.type == "ulod":
        encoded = f"unsigned_lod({value})"
    elif field.type == "slod":
        encoded = f"signed_lod({value}, {field.size})"
    else:
        check(field.type in INTEGER_TYPES | {"bool", "uint/float"}, f"can't write {field.type}")
        match field.modifier:
            case Modifier("log2"):
                encoded = f"log2({value})"
            case Modifier(kind, argument):
                encoded = f"{kind}({value}, {argument})"
    if encoded:
        return f"bits.put_encoded({place}, {encoded})?;"
    return f"bits.put({place}, {value})?;"


def emit_choice(layouts: Layouts, struct: Struct) -> str:
    """The choice's enum, and the code that writes it, with its fields placed as in `struct`."""
    choice = struct.choice
    default = layouts.default_variant(struct)
    check_distinct(map(camel, choice.variants), choice.type)
    variants, arms = [], []
    for variant, names in choice.variants.items():
        fields = [struct.fields[name] for name in names]
        body = ""
        if choice.tag:
            tag = struct.fields[choice.tag]
            value = f"{camel(tag.type)}::{camel(variant)}"
            body += emit_write(layouts, struct, tag, value)
        body += "".join(emit_write(layouts, struct, f, snake(f.name)) for f in fields)

        pattern = declaration = camel(variant)
        if len(fields) == 1:
            declaration += f"({rust_type(layouts, struct, fields[0])})"
            pattern += f"({snake(fields[0].name)})"
        elif fields:
            types = (f"{snake(f.name)}: {rust_type(layouts, struct, f)}" for f in fields)
            declaration += f" {{ {', '.join(types)} }}"
            pattern += f" {{ {', '.join(snake(f.name) for f in fields)} }}"
        derivable = variant == default and not fields
        variants.append(("#[default] " if derivable else "") + f"{declaration},")
        arms.append(f"Self::{pattern} => {{ {body} }}")

    name = camel(choice.type)
    derives_default = default is not None and not choice.variants[default]
    derives = DERIVES + (", Default" if derives_default else "")
    text = f"#[derive({derives})]\npub enum {name} {{ {' '.join(variants)} }}\n"
    if default and not derives_default:
        fields = [struct.fields[name] for name in choice.variants[default]]
        check(len(fields) == 1, f"{choice.type}: its default has several fields")
        value = default_value(layouts, struct, fields[0])
        text += (
            f"impl Default for {name} {{ fn default() -> Self {{"
            f" Self::{camel(default)}({value}) }} }}\n"
        )
    public = ""
    if choice.field is None and struct.packable:
        public = emit_size(struct.bytes, struct.align) + emit_pack(struct.bytes)
    text += f"impl {name} {{ {public}"
    text += "fn write(&self, bits: &mut Bits) -> Result<(), PackError> {"
    return text + f"match *self {{ {' '.join(arms)} }} Ok(()) }} }}\n"


def emit_constants(struct: Struct) -> str:
    text = ""
    for field in struct.fields.values():
        for name, value in field.named_values.items():
            number = f"{value:#x}" if value > 9 else str(value)
            kind = f"u{integer_bits(field)}"
            text += f"pub const {constant(field.name, name)}: {kind} = {number};\n"
        if field.element_bytes:
            name = constant(field.name, "Element Size")
            text += f"pub const {name}: usize = {field.element_bytes};\n"
    return text


def emit_struct(layouts: Layouts, struct: Struct) -> str:
    if struct.choice and struct.choice.field is None:
        return emit_choice(layouts, struct)

    name = camel(struct.name)
    members = struct.members
    check_distinct(map(member_name, members), struct.name)
    required = [m for m in members if not layouts.member_has_default(struct, m)]
    values = []
    derivable = not required
    for member in members:
        if member in required:
            values.append(member_name(member))
            continue
        value = default_value(layouts, struct, member)
        derivable = derivable and value == zero_value(layouts, struct, member)
        values.append(f"{member_name(member)}: {value}")

    fields = (f"pub {member_name(m)}: {member_type(layouts, struct, m)}," for m in members)
    derives = DERIVES + (", Default" if derivable else "")
    text = f"#[derive({derives})]\npub struct {name} {{ {' '.join(fields)} }}\n"
    literal = f"Self {{ {', '.join(values)} }}"
    if not required and not derivable:
        text += f"impl Default for {name} {{ fn default() -> Self {{ {literal} }} }}\n"

    text += f"impl {name} {{ {emit_constants(struct)}"
    if struct.packable:
        text += emit_size(struct.bytes, struct.align)
    if required:
        arguments = (f"{member_name(m)}: {member_type(layouts, struct, m)}" for m in required)
        text += f"pub fn new({', '.join(arguments)}) -> Self {{ {literal} }}\n"
    if struct.packable:
        text += emit_pack(struct.bytes)
    writes = []
    for member in members:
        value = f"self.{member_name(member)}"
        if isinstance(member, Choice):
            writes.append(f"{value}.write(bits)?;")
        else:
            writes.append(emit_write(layouts, struct, member, value))
    text += "fn write(&self, bits: &mut Bits) -> Result<(), PackError> {"
    text += f"{' '.join(writes)} Ok(()) }} }}\n"
    return text + (emit_choice(layouts, struct) if struct.choice else "")


def emit_aggregate(layouts: Layouts, aggregate: Aggregate) -> str:
    name = camel(aggregate.name)
    sections = [s for s in aggregate.sections if s.struct.fields]
    check_distinct((snake(s.name) for s in sections), aggregate.name)
    has_default = all(layouts.has_default(s.struct) for s in sections)
    derives = DERIVES + (", Default" if has_default else "")
    fields = (f"pub {snake(s.name)}: {camel(s.struct.name)}," for s in sections)
    offsets = (
        f"pub const {constant(s.name, 'Offset')}: usize = {s.offset};\n"
        for s in aggregate.sections
    )
    writes = []
    for section in sections:
        target = f"&mut bits.at({section.offset * 8})" if section.offset else "bits"
        writes.append(f"self.{snake(section.name)}.write({target})?;")
    return (
        f"#[derive({derives})]\npub struct {name} {{ {' '.join(fields)} }}\n"
        f"impl {name} {{ {emit_size(aggregate.bytes, aggregate.align)} {''.join(offsets)}"
        f"{emit_pack(aggregate.bytes)}"
        "fn write(&self, bits: &mut Bits) -> Result<(), PackError> {"
        f"{' '.join(writes)} Ok(()) }} }}\n"
    )


def emit_descriptors(layouts: Layouts) -> str:
    structs = [s for s in layouts.structs.values() if s.fields]
    types = ["Pack Error", "Pixel Format", "Problem", "Bits"]
    types += [*layouts.enums, *(s.name for s in structs), *layouts.aggregates]
    types += [s.choice.type for s in structs if s.choice and s.choice.field]
    check_distinct(map(camel, types), "v7.rs")

    parts = [
        "//! Mali v7 (Bifrost) descriptors. genxml/generate.py writes this file: don't edit it.\n",
        "mod pack;\n",
        "use pack::{Bits, align, log2, minus, pack, padded, shr, signed, signed_lod, swizzle,"
        " unsigned_lod};\n",
        "pub use pack::{PackError, PixelFormat, Problem};\n",
    ]
    parts += [emit_enum(enum) for enum in layouts.enums.values()]
    parts += [emit_struct(layouts, struct) for struct in structs]
    parts += [emit_aggregate(layouts, aggregate) for aggregate in layouts.aggregates.values()]
    return rustfmt("\n".join(parts))


def read_leaf(layouts: Layouts, struct: Struct, field: Field) -> str:
    if field.type in layouts.enums:
        read = f"read_{snake(field.type)}(raw)"
        if layouts.is_optional(struct, field):
            return f"if raw.take_zero() {{ None }} else {{ Some({read}) }}"
        return read
    kind = rust_type(layouts, struct, field)
    readers = {"PixelFormat": "pixel_format", "[Channel; 4]": "swizzle"}
    return f"raw.{readers.get(kind, kind)}()"



def read_field(layouts: Layouts, struct: Struct, field: Field, mode: str) -> str:
    if field.type in layouts.structs:
        return f"{mode}_{snake(field.type)}(raw)"
    return read_leaf(layouts, struct, field)


def read_member(layouts: Layouts, struct: Struct, member: Field | Choice, mode: str) -> str:
    if isinstance(member, Choice):
        return f"{mode}_{snake(member.type)}(raw)"
    return read_field(layouts, struct, member, mode)


def emit_choice_reader(layouts: Layouts, struct: Struct, mode: str) -> str:
    choice = struct.choice
    name = camel(choice.type)
    inner = "full" if mode == "full" else "default"
    arms = []
    for i, (variant, names) in enumerate(choice.variants.items()):
        fields = [struct.fields[name] for name in names]
        values = [read_field(layouts, struct, field, inner) for field in fields]
        value = f"{name}::{camel(variant)}"
        if len(fields) == 1:
            value += f"({values[0]})"
        elif fields:
            named = (f"{snake(f.name)}: {v}" for f, v in zip(fields, values))
            value += f" {{ {', '.join(named)} }}"
        arms.append(f"{i} => {value},")
    return (
        f"fn {mode}_{snake(choice.type)}(raw: &mut Raw) -> {name} {{ match raw.u32() {{"
        f'{" ".join(arms)} other => panic!("no variant {{other}}"), }} }}\n'
    )


def emit_struct_readers(layouts: Layouts, struct: Struct) -> str:
    name, function = camel(struct.name), snake(struct.name)
    if struct.choice and struct.choice.field is None:
        text = emit_choice_reader(layouts, struct, "full")
        if layouts.default_variant(struct):
            text += emit_choice_reader(layouts, struct, "chosen")
            return text + (
                f"fn default_{function}(_: &mut Raw) -> {name} {{ {name}::default() }}\n"
            )
        return text + emit_choice_reader(layouts, struct, "default")

    text = ""
    if struct.choice:
        text += emit_choice_reader(layouts, struct, "full")
        mode = "chosen" if layouts.default_variant(struct) else "default"
        text += emit_choice_reader(layouts, struct, mode)
        if mode == "chosen":
            text += (
                f"fn chosen_{function}(raw: &mut Raw) -> {name} {{"
                f" let choice = chosen_{snake(struct.choice.type)}(raw);"
                f" {name} {{ {member_name(struct.choice)}: choice, ..default_{function}(raw) }} }}\n"
            )
    values = (
        f"{member_name(m)}: {read_member(layouts, struct, m, 'full')}" for m in struct.members
    )
    text += f"fn full_{function}(raw: &mut Raw) -> {name} {{ {name} {{ {', '.join(values)} }} }}\n"
    variant_types = {
        s.fields[name].type
        for s in layouts.structs.values()
        if s.choice
        for names in s.choice.variants.values()
        for name in names
    }
    if not struct.packable and struct.name not in variant_types:
        return text

    reads = layouts.default_reads(struct)
    required = [m for m in reads if not layouts.member_has_default(struct, m)]
    arguments = (read_member(layouts, struct, m, "default") for m in required)
    base = f"{name}::new({', '.join(arguments)})" if required else f"{name}::default()"
    others = [
        f"{member_name(m)}: {read_member(layouts, struct, m, 'default')}"
        for m in reads
        if m not in required
    ]
    raw = "raw" if reads else "_"
    body = f"let base = {base}; {name} {{ {', '.join(others)}, ..base }}" if others else base
    return text + f"fn default_{function}({raw}: &mut Raw) -> {name} {{ {body} }}\n"


def emit_aggregate_readers(layouts: Layouts, aggregate: Aggregate) -> str:
    name, function = camel(aggregate.name), snake(aggregate.name)
    sections = [s for s in aggregate.sections if s.struct.fields]
    text = ""
    for mode in ("full", "default"):
        raw = "raw"
        values = (f"{snake(s.name)}: {mode}_{snake(s.struct.name)}(raw)" for s in sections)
        body = f"{name} {{ {', '.join(values)} }}"
        if mode == "default" and not any(layouts.default_reads(s.struct) for s in sections):
            raw, body = "_", f"{name}::default()"
        text += f"fn {mode}_{function}({raw}: &mut Raw) -> {name} {{ {body} }}\n"
    return text


def emit_readers(layouts: Layouts) -> str:
    structs = [s for s in layouts.structs.values() if s.fields]
    packable = [s for s in structs if s.packable]
    aggregates = list(layouts.aggregates.values())
    parts = [
        "//! Reads the types in golden.txt. genxml/generate.py writes this file: don't edit it.\n",
        "use murrine::v7::*;\n",
        "use crate::Raw;\n",
    ]

    cases = [f"{mode}|{s.name}" for s in [*packable, *aggregates] for mode in layouts.modes(s)]
    names = ", ".join(f'"{case}"' for case in cases)
    parts.append(f"pub const CASES: &[&str] = &[{names}];\n")

    arms = []
    for layout in [*packable, *aggregates]:
        for mode in layouts.modes(layout):
            value = f"{mode}_{snake(layout.name)}(raw)"
            arms.append(f'"{mode}|{layout.name}" => {value}.pack().map(Vec::from),')
    parts.append(
        LONG_TABLE + "pub fn pack(case: &str, raw: &mut Raw) -> Result<Vec<u32>, PackError> { match case {"
        f'{" ".join(arms)} other => panic!("unknown case {{other}}"), }} }}\n'
    )

    facts = []
    for layout in [*packable, *aggregates]:
        name = camel(layout.name)
        align = f"{name}::ALIGN" if layout.align else "0"
        facts.append(f'("size|{layout.name}", {name}::SIZE),')
        facts.append(f'("align|{layout.name}", {align}),')
    for aggregate in aggregates:
        for section in aggregate.sections:
            value = f"{camel(aggregate.name)}::{constant(section.name, 'Offset')}"
            facts.append(f'("offset|{aggregate.name}|{section.name}", {value}),')
    for struct in structs:
        for field in struct.fields.values():
            for name in field.named_values:
                value = f"{camel(struct.name)}::{constant(field.name, name)} as usize"
                facts.append(f'("constant|{struct.name}|{field.name}|{name}", {value}),')
    for enum in layouts.enums.values():
        for name in enum.values:
            value = f"{camel(enum.name)}::{camel(name)} as usize"
            facts.append(f'("enum|{enum.name}|{name}", {value}),')
    parts.append(f"pub const FACTS: &[(&str, usize)] = &[{' '.join(facts)}];\n")

    used = {f.type for s in structs for f in s.fields.values()}
    used |= {"Format", "RGB Component Order", "Channel"}
    tags = {s.fields[s.choice.tag].type for s in structs if s.choice and s.choice.tag}
    for enum in layouts.enums.values():
        if enum.name in used - tags:
            name = camel(enum.name)
            values = " ".join(f"{name}::{camel(value)}," for value in enum.values)
            parts.append(
                (LONG_TABLE if len(enum.values) > LONG_ENUM else "")
                + f"pub fn read_{snake(enum.name)}(raw: &mut Raw) -> {name} {{"
                f" raw.choose(&[{values}], |value| value as u32) }}\n"
            )
    parts += [emit_struct_readers(layouts, struct) for struct in structs]
    parts += [emit_aggregate_readers(layouts, aggregate) for aggregate in aggregates]
    return rustfmt("\n".join(parts))


def rustfmt(code: str) -> str:
    command = ["rustfmt", "--edition", "2024", "--config", "use_small_heuristics=Max"]
    done = subprocess.run(command, input=code, capture_output=True, text=True, encoding="utf-8")
    if done.returncode != 0:
        raise LayoutError(f"rustfmt failed:\n{done.stderr}")
    return done.stdout


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    check_only = parser.parse_args().check

    layouts = read_layouts()
    files = {DESCRIPTORS: emit_descriptors(layouts), READERS: emit_readers(layouts)}
    stale = []
    for path, code in files.items():
        if path.exists() and path.read_text(encoding="utf-8") == code:
            continue
        if check_only:
            stale.append(path)
        else:
            path.write_text(code, encoding="utf-8", newline="\n")
            print(f"wrote {path}")
    for path in stale:
        print(f"{path} is out of date: run genxml/generate.py", file=sys.stderr)
    return 1 if stale else 0


if __name__ == "__main__":
    sys.exit(main())
