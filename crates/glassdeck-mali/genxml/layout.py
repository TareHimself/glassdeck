"""Reads Mesa's v7.xml into checked layouts. Anything it doesn't recognise is an error."""

import itertools
import math
import re
import xml.etree.ElementTree as ElementTree
from dataclasses import dataclass, field
from pathlib import Path

XML = Path(__file__).parent / "mesa-26.3.1" / "v7.xml"

ARCH = "7"
WORD_BITS = 32

FIXED_WIDTHS = {
    "bool": 1,
    "float": 32,
    "uint/float": 32,
    "padded": 8,
    "Pixel Format": 22,
    "Component Swizzle": 12,
}
INTEGER_TYPES = {"uint", "hex", "address"}
LOD_TYPES = {"ulod", "slod"}
LEAF_TYPES = INTEGER_TYPES | LOD_TYPES | {"int"} | set(FIXED_WIDTHS)
TYPES_WITHOUT_A_DEFAULT = {"Pixel Format", "Component Swizzle"}

# Mesa leaves these 0, which has no name, when blending is off.
OPTIONAL_ENUM_FIELDS = {("Blend Function", "A"), ("Blend Function", "C")}


class LayoutError(Exception):
    pass


def check(condition: bool, message: str) -> None:
    if not condition:
        raise LayoutError(message)


@dataclass(frozen=True)
class Modifier:
    kind: str
    argument: int | None = None

    def __str__(self) -> str:
        return self.kind if self.argument is None else f"{self.kind}({self.argument})"


@dataclass(frozen=True)
class Enum:
    name: str
    values: dict[str, int]

    @property
    def zero(self) -> str | None:
        return next((name for name, value in self.values.items() if value == 0), None)


@dataclass(frozen=True)
class Field:
    name: str
    start: int
    size: int
    type: str
    modifier: Modifier | None
    default: str | int | float | bool | None
    named_values: dict[str, int]
    prefix: str | None
    element_bytes: int | None

    @property
    def end(self) -> int:
        return self.start + self.size - 1


@dataclass(frozen=True)
class Choice:
    """Fields that overlap, so only one variant's fields can be set. With a `tag`, each variant also
    stands for that value of the tag field. Without a `field`, the choice is the whole struct."""

    type: str
    field: str | None
    tag: str | None
    variants: dict[str, list[str]]


CHOICES = {
    "Attribute Buffer": Choice(
        type="Attribute Buffer Divisor",
        field="Divisor",
        tag=None,
        variants={
            "Padded": ["Divisor"],
            "RP": ["Divisor R", "Divisor P"],
            "RE": ["Divisor R", "Divisor E"],
        },
    ),
    "Internal Blend": Choice(
        type="Internal Blend",
        field=None,
        tag="Mode",
        variants={
            "Shader": ["Shader"],
            "Opaque": ["Fixed-Function"],
            "Fixed-Function": ["Fixed-Function"],
            "Off": [],
        },
    ),
    "Preload": Choice(
        type="Stage Preload",
        field="Stage",
        tag=None,
        variants={"Compute": ["Compute"], "Vertex": ["Vertex"], "Fragment": ["Fragment"]},
    ),
    "Message Preload": Choice(
        type="Message Preload",
        field=None,
        tag="Type",
        variants={"Disabled": [], "LD_VAR": ["LD_VAR"], "VAR_TEX": ["VAR_TEX"]},
    ),
    "Renderer State": Choice(
        type="Secondary Shader Or Message Preloads",
        field="Secondary Shader Or Message Preloads",
        tag=None,
        variants={
            "Secondary Shader": ["Secondary shader"],
            "Message Preloads": ["Message Preload 1", "Message Preload 2"],
        },
    ),
    "ZS CRC Extension": Choice(
        type="ZS CRC Extension Target",
        field="Target",
        tag=None,
        variants={"ZS": ["ZS"], "AFBC ZS": ["AFBC ZS"], "S": ["S"]},
    ),
    "Render Target": Choice(
        type="Render Target",
        field=None,
        tag=None,
        variants={
            "RGB": ["RGB"],
            "YUV": ["YUV"],
            "AFBC RGB": ["AFBC RGB"],
            "AFBC YUV": ["AFBC YUV"],
        },
    ),
    "Primitive Size": Choice(
        type="Primitive Size",
        field=None,
        tag=None,
        variants={"Fixed Sized": ["Fixed Sized"], "Size Array": ["Size Array"]},
    ),
}


@dataclass(frozen=True)
class Struct:
    name: str
    fields: dict[str, Field]
    bytes: int
    align: int | None
    packable: bool
    choice: Choice | None

    @property
    def members(self) -> list[Field | Choice]:
        if self.choice is None:
            return list(self.fields.values())
        chosen = {name for names in self.choice.variants.values() for name in names}
        chosen.add(self.choice.tag)
        members: list[Field | Choice] = []
        for name, member in self.fields.items():
            if name not in chosen:
                members.append(member)
            elif self.choice not in members:
                members.append(self.choice)
        return members


@dataclass(frozen=True)
class Section:
    name: str
    offset: int
    struct: Struct


@dataclass(frozen=True)
class Aggregate:
    name: str
    sections: list[Section]
    bytes: int
    align: int | None


@dataclass
class Layouts:
    enums: dict[str, Enum] = field(default_factory=dict)
    structs: dict[str, Struct] = field(default_factory=dict)
    aggregates: dict[str, Aggregate] = field(default_factory=dict)

    def mask(self, member: Field) -> int:
        """The bits a field can set, counted from its struct's start."""
        if member.type in self.structs:
            return self.struct_mask(self.structs[member.type]) << member.start
        return ((1 << member.size) - 1) << member.start

    def struct_mask(self, struct: Struct) -> int:
        mask = 0
        for member in struct.fields.values():
            mask |= self.mask(member)
        return mask

    def is_optional(self, struct: Struct, member: Field) -> bool:
        return (struct.name, member.name) in OPTIONAL_ENUM_FIELDS

    def has_default(self, struct: Struct) -> bool:
        return all(self.member_has_default(struct, member) for member in struct.members)

    def member_has_default(self, struct: Struct, member: Field | Choice) -> bool:
        if isinstance(member, Choice):
            return self.default_variant(struct) is not None
        if member.default is not None:
            return True
        if member.type in self.enums:
            return self.is_optional(struct, member) or self.enums[member.type].zero is not None
        if member.type in self.structs:
            return self.has_default(self.structs[member.type])
        return member.type not in TYPES_WITHOUT_A_DEFAULT

    def default_variant(self, struct: Struct) -> str | None:
        """None when the variants' defaults aren't all the same bits, so the caller has to choose."""
        choice = struct.choice
        if choice.tag:
            variant = self.enums[struct.fields[choice.tag].type].zero
            return variant if variant and not choice.variants[variant] else None
        fields = {name for names in choice.variants.values() for name in names}
        if all(self.defaults_to_zero_bits(struct, struct.fields[name]) for name in fields):
            return next(iter(choice.variants))
        return None

    def default_reads(self, struct: Struct) -> list[Field | Choice]:
        """The members the defaults can't pack without: first those `new` takes, then those whose
        default is out of range."""
        required = [m for m in struct.members if not self.member_has_default(struct, m)]
        others = [m for m in struct.members if m not in required and self.default_is_invalid(m)]
        return required + others

    def modes(self, layout: "Struct | Aggregate") -> list[str]:
        """How tests build a value: every member given, only what `default_reads` lists given, or
        those and the variant given."""
        has_choice = isinstance(layout, Struct) and layout.choice is not None
        chosen = ["chosen"] if has_choice and self.default_variant(layout) else []
        return ["full", "default", *chosen]

    def reads(self, struct: Struct, mode: str) -> list[Field | Choice]:
        if mode == "full":
            return struct.members
        chosen = [struct.choice] if mode == "chosen" else []
        return chosen + self.default_reads(struct)

    def default_is_invalid(self, member: Field | Choice) -> bool:
        if isinstance(member, Choice):
            return False
        if member.type in self.structs:
            return bool(self.default_reads(self.structs[member.type]))
        return member.default is None and zero_bits_value(member) != 0

    def defaults_to_zero_bits(self, struct: Struct, member: Field) -> bool:
        if member.type in self.structs:
            inner = self.structs[member.type]
            return all(self.defaults_to_zero_bits(inner, f) for f in inner.fields.values())
        if member.type in self.enums:
            if member.default is not None:
                return self.enums[member.type].values[member.default] == 0
            return self.member_has_default(struct, member)
        if member.type in TYPES_WITHOUT_A_DEFAULT:
            return False
        return (member.default or 0) == zero_bits_value(member)


def zero_bits_value(member: Field) -> int:
    """The value that packs as 0."""
    if member.type == "padded":
        return 1
    match member.modifier:
        case Modifier("minus", by):
            return by
        case Modifier("log2"):
            return 1
    return 0


ATTRIBUTES = {
    "panxml": ({"arch"}, set()),
    "enum": ({"name"}, set()),
    "value": ({"name", "value"}, set()),
    "struct": ({"name"}, {"size", "align", "no-direct-packing"}),
    "field": (
        {"name", "size", "start", "type"},
        {"default", "modifier", "prefix", "element", "count"},
    ),
    "aggregate": ({"name"}, {"size", "align"}),
    "section": ({"name", "offset", "type"}, set()),
}
CHILDREN = {
    "panxml": {"enum", "struct", "aggregate"},
    "enum": {"value"},
    "value": set(),
    "struct": {"field"},
    "field": {"value"},
    "aggregate": {"section"},
    "section": set(),
}


def check_element(element: ElementTree.Element) -> None:
    check(element.tag in ATTRIBUTES, f"unknown element <{element.tag}>")
    required, optional = ATTRIBUTES[element.tag]
    where = f"<{element.tag} name={element.get('name')!r}>"
    missing = required - element.attrib.keys()
    check(not missing, f"{where} has no {sorted(missing)}")
    unknown = element.attrib.keys() - required - optional
    check(not unknown, f"{where} has unknown attributes {sorted(unknown)}")
    check(not (element.text or "").strip(), f"{where} has text")
    for child in element:
        check(child.tag in CHILDREN[element.tag], f"{where} has a <{child.tag}>")
        check(not (child.tail or "").strip(), f"{where} has text")
        check_element(child)


def add(table: dict, name: str, value) -> None:
    check(name not in table, f"{name!r} is defined twice")
    table[name] = value


def read_values(element: ElementTree.Element) -> dict[str, int]:
    values: dict[str, int] = {}
    for value in element:
        add(values, value.get("name"), int(value.get("value"), 0))
    return values


def read_enum(element: ElementTree.Element) -> Enum:
    name = element.get("name")
    values = read_values(element)
    check(len(values) > 0, f"{name} has no values")
    check(len(set(values.values())) == len(values), f"{name} has two names for a value")
    check(min(values.values()) >= 0, f"{name} has a negative value")
    return Enum(name, values)


def read_start(text: str, where: str) -> int:
    if ":" not in text:
        return int(text)
    word, bit = map(int, text.split(":"))
    check(bit < WORD_BITS, f"{where} starts past its word")
    return word * WORD_BITS + bit


def read_modifier(text: str | None, where: str) -> Modifier | None:
    if text is None:
        return None
    if text == "log2":
        return Modifier("log2")
    found = re.fullmatch(r"(shr|minus|align)\((\d+)\)", text)
    check(found is not None, f"{where} has an unknown modifier {text!r}")
    kind, argument = found[1], int(found[2])
    check(argument > 0, f"{where} has a modifier by 0")
    check(kind != "align" or argument.bit_count() == 1, f"{where} isn't aligned to a power of two")
    return Modifier(kind, argument)


def constant_name(*parts: str) -> str:
    return re.sub(r"[^A-Za-z0-9]+", "_", "_".join(parts)).upper()


def read_default(layouts: Layouts, element: ElementTree.Element, named: dict[str, int], where: str):
    text, kind = element.get("default"), element.get("type")
    if text is None:
        return None
    if kind in layouts.enums:
        check(text in layouts.enums[kind].values, f"{where} defaults to unknown {text!r}")
        return text
    if kind == "bool":
        check(text in ("true", "false"), f"{where} defaults to unknown {text!r}")
        return text == "true"
    if kind in LOD_TYPES or kind == "float":
        infinity = re.fullmatch(r"([+-])INFINITY", text)
        value = float(infinity[1] + "inf") if infinity else float(text)
        check(not math.isnan(value), f"{where} defaults to NaN")
        return value
    if kind == "uint/float":
        check(float(text) == 0, f"{where} defaults to {text!r}, not 0")
        return 0
    check(kind in INTEGER_TYPES | {"int", "padded"}, f"{where} can't have a default")
    prefix = [element.get("prefix")] if element.get("prefix") else []
    constants = {constant_name(*prefix, name): value for name, value in named.items()}
    return constants[text] if text in constants else int(text, 0)


def read_field(
    layouts: Layouts, struct: str, element: ElementTree.Element, siblings: set[str]
) -> Field:
    name, kind, size = element.get("name"), element.get("type"), int(element.get("size"))
    where = f"{struct}: {name}"
    start = read_start(element.get("start"), where)
    modifier = read_modifier(element.get("modifier"), where)
    named = read_values(element)
    check(start >= 0 and size > 0, f"{where} has no bits")

    if kind in layouts.structs:
        check(modifier is None and not named, f"{where} is a struct with a modifier or values")
        extent = layouts.struct_mask(layouts.structs[kind]).bit_length()
        check(extent <= size, f"{where} is smaller than {kind}")
    else:
        check(kind in LEAF_TYPES or kind in layouts.enums, f"{where} has unknown type {kind!r}")
        check(start % WORD_BITS + size <= 64, f"{where} spans more than two words")
        check(FIXED_WIDTHS.get(kind, size) == size, f"{where} has the wrong size for {kind}")
        check(kind not in LOD_TYPES | {"int"} or size <= 32, f"{where} is too big for {kind}")
        check(kind != "float" or start % WORD_BITS == 0, f"{where} isn't a whole word")
    if modifier:
        check(kind in INTEGER_TYPES, f"{where} has a modifier on {kind}")
        shift = modifier.argument if modifier.kind == "shr" else 0
        check(size + shift <= 64, f"{where} is more than 64 bits before its modifier")
    if kind in layouts.enums:
        largest = max(layouts.enums[kind].values.values())
        check(largest < 1 << size, f"{where} is too small for {kind}")
    if named:
        check(kind in INTEGER_TYPES, f"{where} has named values but is {kind}")
    check(element.get("prefix") is None or bool(named), f"{where} has a prefix but no values")

    element_bytes = None
    if "element" in element.attrib.keys() or "count" in element.keys():
        check(kind == "address", f"{where} has an element or count but isn't an address")
        check(element.get("count") in siblings, f"{where} counts an unknown field")
        element_bytes = int(element.get("element", "0"))
        check(element_bytes > 0, f"{where} has no element size")

    default = read_default(layouts, element, named, where)
    prefix = element.get("prefix")
    return Field(name, start, size, kind, modifier, default, named, prefix, element_bytes)


def read_align(element: ElementTree.Element) -> int | None:
    if element.get("align") is None:
        return None
    align = int(element.get("align"))
    check(align.bit_count() == 1 and align >= 4, f"{element.get('name')} has a bad align")
    return align


def maximal_compatible_sets(conflicts: dict[str, set[str]]) -> set[frozenset[str]]:
    """Every set of fields that don't conflict and that no other conflicting field can join."""
    sets = set()
    for count in range(1, len(conflicts) + 1):
        for names in itertools.combinations(conflicts, count):
            blocked = set().union(*(conflicts[name] for name in names))
            if blocked.isdisjoint(names) and blocked | set(names) == conflicts.keys():
                sets.add(frozenset(names))
    return sets


def check_choice(layouts: Layouts, name: str, fields: dict[str, Field]) -> Choice | None:
    masks = {f.name: layouts.mask(f) for f in fields.values()}
    conflicts = {
        a: {b for b in masks if a != b and masks[a] & masks[b]}
        for a in masks
        if any(a != b and masks[a] & masks[b] for b in masks)
    }
    choice = CHOICES.get(name)
    if choice is None:
        check(not conflicts, f"{name} has overlapping fields and no choice: {sorted(conflicts)}")
        return None

    allowed = maximal_compatible_sets(conflicts)
    used = {frozenset(names) for names in choice.variants.values()}
    if choice.tag:
        check(choice.tag not in conflicts, f"{name}: its tag overlaps something")
        tag = layouts.enums[fields[choice.tag].type]
        check(choice.variants.keys() == tag.values.keys(), f"{name}: variants don't match its tag")
        used.discard(frozenset())
    check(used == allowed, f"{name}: variants {used} don't match its overlaps {allowed}")
    if choice.field is None:
        covered = conflicts.keys() | ({choice.tag} if choice.tag else set())
        check(covered == fields.keys(), f"{name} has fields outside its choice")
    return choice


def read_struct(layouts: Layouts, element: ElementTree.Element) -> Struct:
    name = element.get("name")
    siblings = {child.get("name") for child in element}
    fields: dict[str, Field] = {}
    for child in element:
        add(fields, child.get("name"), read_field(layouts, name, child, siblings))

    packable = element.get("no-direct-packing") is None
    check(packable or element.get("no-direct-packing") == "true", f"{name}: no-direct-packing")
    used = max((f.end // 8 + 1 for f in fields.values()), default=0)
    size = int(element.get("size", "0")) * 4 or used
    check(size >= used, f"{name} is smaller than its fields")
    check(not packable or (size > 0 and size % 4 == 0), f"{name} isn't whole words")
    choice = check_choice(layouts, name, fields)
    return Struct(name, fields, size, read_align(element), packable, choice)


def read_aggregate(layouts: Layouts, element: ElementTree.Element) -> Aggregate:
    name = element.get("name")
    sections = []
    end = 0
    for child in element:
        offset, struct = int(child.get("offset")), layouts.structs.get(child.get("type"))
        check(struct is not None, f"{name} has a section of unknown type {child.get('type')!r}")
        check(struct.packable, f"{name} has a section that can't be packed")
        check(offset % 4 == 0 and offset >= end, f"{name}: {child.get('name')} is out of place")
        end = offset + struct.bytes
        sections.append(Section(child.get("name"), offset, struct))
    check(len({s.name for s in sections}) == len(sections), f"{name} repeats a section")
    size = int(element.get("size", "0")) or end
    check(size >= end and size % 4 == 0, f"{name} has the wrong size")
    return Aggregate(name, sections, size, read_align(element))


def read_layouts(path: Path = XML) -> Layouts:
    root = ElementTree.parse(path).getroot()
    check(root.tag == "panxml", f"{path} isn't genxml")
    check_element(root)
    check(root.get("arch") == ARCH, f"{path} is for arch {root.get('arch')}")

    layouts = Layouts()
    names: dict[str, None] = {}
    for element in root:
        name = element.get("name")
        check(name not in LEAF_TYPES, f"{name!r} is already a type")
        add(names, name, None)
        match element.tag:
            case "enum":
                layouts.enums[name] = read_enum(element)
            case "struct":
                layouts.structs[name] = read_struct(layouts, element)
            case "aggregate":
                layouts.aggregates[name] = read_aggregate(layouts, element)

    for name in CHOICES:
        check(name in layouts.structs, f"there's a choice for {name}, which doesn't exist")
    for struct, member in OPTIONAL_ENUM_FIELDS:
        optional = layouts.structs[struct].fields[member]
        check(optional.default is None, f"{struct}: {member} is optional but has a default")
        check(layouts.enums[optional.type].zero is None, f"{struct}: {member} needn't be optional")
    return layouts


def summary(layouts: Layouts) -> list[str]:
    """One line per struct, field and section, in the form golden.py gets from Mesa's parser."""
    lines = []
    for struct in layouts.structs.values():
        lines.append(f"struct|{struct.name}|{struct.bytes}|{struct.align}")
        for f in struct.fields.values():
            lines.append(f"field|{struct.name}|{f.name}|{f.start}|{f.end}|{f.type}|{f.modifier}")
    for aggregate in layouts.aggregates.values():
        lines.append(f"aggregate|{aggregate.name}|{aggregate.bytes}|{aggregate.align}")
        for section in aggregate.sections:
            struct = section.struct.name
            lines.append(f"section|{aggregate.name}|{section.name}|{section.offset}|{struct}")
    return sorted(lines)
