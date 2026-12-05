-- options.luau: what the user can set for a package. It runs again whenever a value changes, with
-- `current` holding the values; every run must declare the same options, and values only change what's shown.

-- From field.color(default): a colour picker
declare extern type ColorField with
    -- false hides the alpha slider
    function alpha(self, shown: boolean): ColorField
end

-- From field.range(default, min, max): a slider
declare extern type RangeField with
    -- the gap between the values it stops at; above 0
    function step(self, step: number): RangeField
    -- shown after the value, such as "%"
    function unit(self, unit: string): RangeField
end

-- From field.number(default): a number box
declare extern type NumberField with
    -- the smallest value it takes
    function min(self, min: number): NumberField
    -- the largest value it takes
    function max(self, max: number): NumberField
    -- the gap between the values it steps through; above 0
    function step(self, step: number): NumberField
    -- shown after the value, such as "px"
    function unit(self, unit: string): NumberField
end

-- From field.toggle(default): a switch
declare extern type ToggleField with
end

-- From field.text(default): a text box
declare extern type TextField with
    -- shown while it's empty
    function placeholder(self, text: string): TextField
    -- the most characters it takes, a whole number above 0
    function max_length(self, length: number): TextField
end

-- From field.choice(default, values): one of values, picked from a list
declare extern type ChoiceField with
end

-- Any option's field, for option
export type Field = ColorField | RangeField | NumberField | ToggleField | TextField | ChoiceField

-- What option gives back, to change how the option shows
declare extern type OptionHandle with
    -- purely visual: the option exists and keeps its value either way
    function visible(self, shown: boolean): OptionHandle
    -- help text shown with the option
    function hint(self, text: string): OptionHandle
end

-- What kind each option is: option("speed", field.range(1, 0.25, 2))
declare field: {
    -- a colour picker
    color: (default: Color) -> ColorField,
    -- a slider from min to max
    range: (default: number, min: number, max: number) -> RangeField,
    -- a number box
    number: (default: number) -> NumberField,
    -- a switch, on or off
    toggle: (default: boolean) -> ToggleField,
    -- a line of text
    text: (default: string) -> TextField,
    -- one of values; default is the one picked at first
    choice: (default: string, values: { string }) -> ChoiceField,
}

-- The label defaults from the key: "drift_speed" reads "Drift speed"
declare option: ((key: string, field: Field) -> OptionHandle) & ((key: string, label: string, field: Field) -> OptionHandle)
-- Options grouped under a heading, read as current.<section>.<option>. The label defaults from the key
declare section: ((key: string, body: () -> ()) -> ()) & ((key: string, label: string, body: () -> ()) -> ())
-- A heading between options; it holds no value
declare function heading(text: string): ()
