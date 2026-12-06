-- In `options.luau` you declare the options people can set for the package in the app. It runs again whenever
-- a value changes, with the values in `current`. Every run has to declare the same options, and `current` can
-- only change how they show.

-- A colour picker, made by `field.color(default)`.
declare extern type ColorField with
    -- Whether the alpha slider shows. `false` hides it.
    function alpha(self, shown: boolean): ColorField
end

-- A slider, made by `field.range(default, min, max)`.
declare extern type RangeField with
    -- The gap between the values it stops at, which must be above 0.
    function step(self, step: number): RangeField
    -- Text shown after the value, such as `"%"`.
    function unit(self, unit: string): RangeField
end

-- A number box, made by `field.number(default)`.
declare extern type NumberField with
    -- The smallest value it takes.
    function min(self, min: number): NumberField
    -- The largest value it takes.
    function max(self, max: number): NumberField
    -- The gap between the values it steps through, which must be above 0.
    function step(self, step: number): NumberField
    -- Text shown after the value, such as `"px"`.
    function unit(self, unit: string): NumberField
end

-- A switch, made by `field.toggle(default)`.
declare extern type ToggleField with
end

-- A text box, made by `field.text(default)`.
declare extern type TextField with
    -- Text shown while the box is empty.
    function placeholder(self, text: string): TextField
    -- The most characters it takes, which must be a whole number above 0.
    function max_length(self, length: number): TextField
end

-- A list to pick one of `values` from, made by `field.choice(default, values)`.
declare extern type ChoiceField with
end

-- Any kind of field, to give to `option`.
export type Field = ColorField | RangeField | NumberField | ToggleField | TextField | ChoiceField

-- What `option` and `secret` return, to change how the option shows.
declare extern type OptionHandle with
    -- Shows or hides the option. A hidden option still keeps its value.
    function visible(self, shown: boolean): OptionHandle
    -- Help text shown with the option.
    function hint(self, text: string): OptionHandle
end

-- The kinds of option, as in `option("speed", field.range(1, 0.25, 2))`.
declare field: {
    -- A colour picker.
    color: (default: Color) -> ColorField,
    -- A slider from `min` to `max`.
    range: (default: number, min: number, max: number) -> RangeField,
    -- A number box.
    number: (default: number) -> NumberField,
    -- A switch, on or off.
    toggle: (default: boolean) -> ToggleField,
    -- A line of text.
    text: (default: string) -> TextField,
    -- One of `values`, picked from a list. `default` is the one picked at first.
    choice: (default: string, values: { string }) -> ChoiceField,
}

-- Declares an option. Without a label, the app makes one from the key, so `"drift_speed"` shows as "Drift
-- speed".
declare option: ((key: string, field: Field) -> OptionHandle) & ((key: string, label: string, field: Field) -> OptionHandle)
-- Groups options under a heading. Read them as `current.<section>.<option>`. Without a label, the app makes
-- one from the key.
declare section: ((key: string, body: () -> ()) -> ()) & ((key: string, label: string, body: () -> ()) -> ())
-- A heading between options. It holds no value.
declare function heading(text: string): ()
-- Declares a secret, such as an API token. People type it into the app, which keeps it in the computer's
-- secret store. Only your `host.luau` can read it, as `options.<key>`, and it's `nil` until someone sets it.
-- It has no default, and `options.luau` can't read it. Without a label, the app makes one from the key.
declare secret: ((key: string) -> OptionHandle) & ((key: string, label: string) -> OptionHandle)
