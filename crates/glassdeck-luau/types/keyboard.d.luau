-- keyboard.luau: runs on the keyboard, draws in the widget's own rectangle.
-- Callbacks are registered on the injected `script` table, script.on.draw(function(ui) ... end), and the
-- script keeps its state in its own locals.
-- Colors are "#rrggbb" or "#rrggbbaa". Coordinates are local: (0, 0) is the widget's top-left.
-- At the top level every call draws where its x and y say. Inside ui:row, ui:column or ui:stack the
-- container places its children instead, and x, y, right and bottom need position = "absolute".

-- Pixels, a share of the container like "50%", or "fit" (the default): the element's own size
export type Length = number | string

export type TextOptions = {
    x: number?,
    y: number?,
    -- "fill", only in a container: the largest size that fits the text's box
    size: (number | "fill")?,
    color: string?,
    -- "left", "center" or "right": within w when given, otherwise around x
    align: ("left" | "center" | "right")?,
    -- the width the text fits in; overflow says what happens when it's wider
    w: Length?,
    -- "ellipsis" (the default) cuts it with "…"; "shrink" scales it down, to min_size; "wrap" breaks it onto
    -- more lines, at most lines or as many as fit h; "scroll" pans it back and forth; "clip" cuts it off
    overflow: ("ellipsis" | "shrink" | "wrap" | "scroll" | "clip")?,
    min_size: number?,
    lines: number?,
    -- a multiple of size; 1.2 by default
    line_height: number?,
    h: Length?,
    -- pixels per second, 30 by default, and seconds held at each end, 1.5 by default
    speed: number?,
    pause: number?,
    -- a .ttf or .otf the package bundles, from script.resources; the built-in font otherwise
    font: Resource?,
    grow: number?,
    position: "absolute"?,
    right: number?,
    bottom: number?,
}

-- In a container, ui:rect takes only these, plus w, h, grow and position
-- A soft shadow under the box: half-transparent black, 8 pixels of blur, not moved, unless given
export type Shadow = { color: string?, blur: number?, x: number?, y: number? }

export type RectOptions = {
    fill: Paint?,
    shadow: Shadow?,
    stroke: string?,
    stroke_width: number?,
    radius: number?,
    w: Length?,
    h: Length?,
    grow: number?,
    position: "absolute"?,
    x: number?,
    y: number?,
    right: number?,
    bottom: number?,
}

-- How an element sits in its container: grow shares out the spare room along it, position = "absolute"
-- takes it out of the flow, pinned by x, y, right and bottom
export type Placement = {
    w: Length?,
    h: Length?,
    grow: number?,
    position: "absolute"?,
    x: number?,
    y: number?,
    right: number?,
    bottom: number?,
}

-- At the top level x, y, w and h default to the whole module
export type ImageOptions = Placement & { radius: number? }

-- cell: which cell to draw, counting from 1; it wraps, so a counter that keeps going up loops
export type SpriteOptions = ImageOptions & { cell: number? }

export type BarOptions = Placement & { color: string? }

-- fill: a color for the area under the line
export type GraphOptions = Placement & { color: string?, fill: string?, min: number?, max: number? }

export type ContainerOptions = Placement & {
    gap: number?,
    -- every side, or each one
    padding: (number | { top: number?, right: number?, bottom: number?, left: number? })?,
    -- across the container
    align: ("start" | "center" | "end" | "stretch")?,
    -- along it
    justify: ("start" | "center" | "end" | "between" | "around" | "evenly")?,
    fill: Paint?,
    shadow: Shadow?,
    stroke: string?,
    stroke_width: number?,
    radius: number?,
}

-- What a group does to what's drawn in it, as one layer: alpha 0 to 1, rotate in degrees clockwise and
-- scale both about the group's centre, and clip to keep only what's inside its box
export type GroupOptions = ContainerOptions & { alpha: number?, rotate: number?, scale: number?, clip: boolean? }

export type Box = { width: number, height: number }

export type ArcOptions = { width: number?, color: string? }

-- A shape to draw with ui:path, built once: each call adds to it and returns it, so calls chain.
-- Angles are degrees clockwise from 12 o'clock, as ui:arc takes them.
declare extern type Path with
    -- starts a new outline at x, y
    function move(self, x: number, y: number): Path
    function line(self, x: number, y: number): Path
    -- a curve bending toward the control point cx, cy
    function quad(self, cx: number, cy: number, x: number, y: number): Path
    -- a curve bending toward two control points
    function cubic(self, ax: number, ay: number, bx: number, by: number, x: number, y: number): Path
    -- around a circle from one angle to another; joins on with a line, or starts there on an empty path
    function arc(self, cx: number, cy: number, r: number, from: number, to: number): Path
    -- back to where the outline started
    function close(self): Path
end

declare path: {
    new: () -> Path,
    circle: (cx: number, cy: number, r: number) -> Path,
    -- radius rounds the corners
    rect: (x: number, y: number, w: number, h: number, radius: number?) -> Path,
    -- x, y pairs: { x1, y1, x2, y2, x3, y3, ... }
    polygon: (points: { number }) -> Path,
    -- SVG path data, such as an icon's "M4 12 L12 4 Z"
    svg: (data: string) -> Path,
}

-- A .png cut into equal cells, read left to right, then top to bottom. Drawn a cell at a time with ui:sprite.
declare extern type Sprite with
    cells: number
end

declare sprite: {
    -- cell: each cell's size in pixels, which the sheet's size must be a whole number of; cells: how many
    -- are used, when the last row isn't full
    new: (sheet: Resource, options: { cell: { w: number, h: number }, cells: number? }) -> Sprite,
}

-- viewbox: { x, y, w, h }, the coordinates the path is in, fitted to its box; without one, the box's
-- own pixels. stroke_width is in pixels; strokes have round joins and caps.
export type PathOptions = Placement & {
    fill: Paint?,
    stroke: string?,
    stroke_width: number?,
    viewbox: { number }?,
}

declare extern type Ui with
    width: number
    height: number

    -- Drawing, only inside script.on.draw
    function text(self, text: string, options: TextOptions?): ()
    -- ui:rect(x, y, w, h, options) at the top level, ui:rect(options) in a container
    function rect(self, x: number | RectOptions?, y: number?, w: number?, h: number?, options: RectOptions?): ()
    function bar(self, fraction: number, options: BarOptions?): ()
    function graph(self, values: { number }, options: GraphOptions?): ()
    -- an .svg or .png: ui:image(script.resources.icons.dot, ...)
    function image(self, image: Resource, options: ImageOptions?): ()
    -- one cell of a sprite, placed and sized like an image: ui:sprite(flame, { cell = step })
    function sprite(self, sprite: Sprite, options: SpriteOptions?): ()
    -- degrees, clockwise from 12 o'clock
    function arc(self, cx: number, cy: number, r: number, from: number, to: number, options: ArcOptions?): ()
    -- a path from the path table, filled with the nonzero rule, stroked, or both
    function path(self, shape: Path, options: PathOptions?): ()

    -- Containers: children run inside build and are placed in call order
    function row(self, options: ContainerOptions?, build: () -> ()): ()
    function column(self, options: ContainerOptions?, build: () -> ()): ()
    -- children layered in one box
    function stack(self, options: ContainerOptions?, build: () -> ()): ()
    -- a stack whose contents are faded, turned, scaled or clipped together
    function group(self, options: GroupOptions?, build: () -> ()): ()
    -- a laid out box, drawn by hand: inside draw, (0, 0) is the box's top-left and ui.width and ui.height its size
    function box(self, options: Placement?, draw: (box: Box) -> ()): ()
end

-- Each callback is registered once; a second call is an error.
export type Widget = {
    on: OptionsEvent & {
        -- Draws the widget, with the only Ui there is; required
        draw: (callback: (ui: Ui) -> ()) -> (),
        -- The widget was resized; it redraws after
        resize: (callback: (w: number, h: number) -> ()) -> (),
        -- Before a hot reload; what it returns is script.saved in the next run
        unload: (callback: () -> any) -> (),
    },
    -- What script.on.unload's returned before a hot reload; nil on a fresh start
    saved: any,
    every: (seconds: number, callback: () -> ()) -> (),
    -- runs script.on.draw's again; apart from starting and resizing, only this and request_frame do
    redraw: () -> (),
    -- runs once at the next screen refresh, then script.on.draw's runs; ask again to keep animating
    request_frame: (callback: (dt: number) -> ()) -> (),
    -- assets/keyboard/ as tables: script.resources.icons.rain is icons/rain.svg (see resources.d.luau)
    resources: KeyboardResources,
    -- a file in assets/keyboard/ by a path built while running, like "icons/" .. name .. ".svg"
    resource: (name: string) -> Resource,
}

-- This script: its callbacks and its files
declare script: Widget

-- Messages from the host half (bridge.luau): bridge.on.<message>(callback)
declare bridge: { on: MessagesHeard }

-- The host half: host.bridge.<message>(value) sends it one (bridge.luau)
declare host: { bridge: MessagesSent }

-- What the host half sent with live.put; draws nothing until it arrives. Names are one word.
declare live: { resource: (name: string) -> Resource }
