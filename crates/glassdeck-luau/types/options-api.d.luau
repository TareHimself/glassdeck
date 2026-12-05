-- options.luau: what the user can set for a package. It runs again whenever a value changes, with
-- `current` holding the values; every run must declare the same options, and values only change what's shown.

-- From color(default): a colour picker
declare extern type ColorBuilder with
    -- false hides the alpha slider
    function alpha(self, shown: boolean): ColorBuilder
end

-- From range(default, min, max): a slider
declare extern type RangeBuilder with
    -- the gap between the values it stops at; above 0
    function step(self, step: number): RangeBuilder
    -- shown after the value, such as "%"
    function unit(self, unit: string): RangeBuilder
end

-- From number(default): a number box
declare extern type NumberBuilder with
    -- the smallest value it takes
    function min(self, min: number): NumberBuilder
    -- the largest value it takes
    function max(self, max: number): NumberBuilder
    -- the gap between the values it steps through; above 0
    function step(self, step: number): NumberBuilder
    -- shown after the value, such as "px"
    function unit(self, unit: string): NumberBuilder
end

-- From toggle(default): a switch
declare extern type ToggleBuilder with
end

-- From text(default): a text box
declare extern type TextBuilder with
    -- shown while it's empty
    function placeholder(self, text: string): TextBuilder
    -- the most characters it takes, a whole number above 0
    function max_length(self, length: number): TextBuilder
end

-- From choice(default, values): one of values, picked from a list
declare extern type ChoiceBuilder with
end

-- Any option's builder, for option
export type Builder = ColorBuilder | RangeBuilder | NumberBuilder | ToggleBuilder | TextBuilder | ChoiceBuilder

-- What option gives back, to change how the option shows
declare extern type OptionHandle with
    -- purely visual: the option exists and keeps its value either way
    function visible(self, shown: boolean): OptionHandle
    -- help text shown with the option
    function hint(self, text: string): OptionHandle
end

-- "#rgb", "#rrggbb", "#rrggbbaa", or a vector of r, g, b, a from 0 to 1
declare function color(default: string | vector): ColorBuilder
-- a slider from min to max
declare function range(default: number, min: number, max: number): RangeBuilder
-- a number box
declare function number(default: number): NumberBuilder
-- a switch, on or off
declare function toggle(default: boolean): ToggleBuilder
-- a line of text
declare function text(default: string): TextBuilder
-- one of values; default is the one picked at first
declare function choice(default: string, values: { string }): ChoiceBuilder

-- The label defaults from the key: "drift_speed" reads "Drift speed"
declare option: ((key: string, builder: Builder) -> OptionHandle) & ((key: string, label: string, builder: Builder) -> OptionHandle)
-- Options grouped under a heading, read as current.<section>.<option>. The label defaults from the key
declare section: ((key: string, body: () -> ()) -> ()) & ((key: string, label: string, body: () -> ()) -> ())
-- A heading between options; it holds no value
declare function heading(text: string): ()
