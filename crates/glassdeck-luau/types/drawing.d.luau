-- Drawing on the keyboard: the `Ui` that a widget's or a key effect's `keyboard.luau` draws with, and its
-- paths and sprites.
-- Colours are `Color` values, from `color.hex` and the other `color` helpers. Coordinates are local:
-- (0, 0) is the top-left of what's being drawn, which is a widget's rectangle or a key effect's drawing
-- area. Points and sizes are vectors, made with `vector.create(x, y)`.
-- At the top level, every call draws a box, and the box's pivot sits at its offset. Inside `ui:row`,
-- `ui:column` or `ui:stack`, the container places its children instead, and `left`, `top`, `right` and
-- `bottom` need `position = "absolute"`.

-- A length: pixels, a share of the container such as `"50%"`, or `"fit"` (the default) for the
-- element's own size.
export type Length = number | string

-- Where a box sits at the top level: its `pivot` sits at `offset`, and both are (0, 0) by default. A
-- pivot of 0 is the box's top-left, 1 its bottom-right and 0.5 its centre. Give one number for both
-- directions, or a vector.
export type Pinned = { offset: vector?, pivot: (number | vector)? }

-- A box's size at the top level: its width and height, or one number for both. By default it's the
-- whole widget or drawing area.
export type Boxed = Pinned & { size: (number | vector)? }

-- How an element sits in its container. `grow` shares out the spare room along it, and
-- `position = "absolute"` takes it out of the flow, pinned by `left`, `top`, `right` and `bottom`.
export type Placement = {
    -- The width, `"fit"` by default.
    w: Length?,
    -- The height, `"fit"` by default.
    h: Length?,
    -- Its share of the spare room along its row or column. It's 0 by default, so it keeps its size.
    grow: number?,
    -- Set to `"absolute"` to take it out of the row or column and pin it by `left`, `top`, `right` and
    -- `bottom`.
    position: "absolute"?,
    -- Pixels from the container's left edge.
    left: number?,
    -- Pixels from the container's top edge.
    top: number?,
    -- Pixels from the container's right edge.
    right: number?,
    -- Pixels from the container's bottom edge.
    bottom: number?,
}

-- Options for `ui:text`. At the top level, text without a `size` is as big as it measures, with its
-- pivot at `offset`. With a `size`, it fits in that box, placed by `align` and `overflow`.
export type TextOptions = Placement & Pinned & {
    -- The box the text fits in, which `align` and `overflow` need. One number makes a square.
    size: (number | vector)?,
    -- The text's size in pixels, 16 by default, or `"fill"` for the largest that fits the text's box.
    font_size: (number | "fill")?,
    -- The text's colour, white by default.
    color: Color?,
    -- Where the text sits in its box: `"left"`, `"center"` or `"right"`.
    align: ("left" | "center" | "right")?,
    -- What happens when the text doesn't fit. `"ellipsis"` (the default) cuts it with "…". `"shrink"`
    -- scales it down, as far as `min_font_size`. `"wrap"` breaks it onto more lines, at most `lines` or
    -- as many as fit. `"scroll"` pans it back and forth. `"clip"` cuts it off.
    overflow: ("ellipsis" | "shrink" | "wrap" | "scroll" | "clip")?,
    -- With `"shrink"`, the smallest the text gets. Below that, it's cut with "…". There's no limit by
    -- default.
    min_font_size: number?,
    -- With `"wrap"`, the most lines it takes. By default, as many as fit.
    lines: number?,
    -- The line height, as a multiple of `font_size`, 1.2 by default.
    line_height: number?,
    -- With `"scroll"`, how fast it pans in pixels per second, 30 by default.
    speed: number?,
    -- With `"scroll"`, how many seconds it waits at each end, 1.5 by default.
    pause: number?,
    -- A `.ttf` or `.otf` font the package bundles, from `script.resources`. Without one, the text uses
    -- the built-in font.
    font: Resource?,
}

-- A colour or a gradient, to fill a shape with.
export type Paint = Color | Gradient

-- A soft shadow under the box. By default it's half-transparent black, with 8 pixels of blur and no
-- offset.
export type Shadow = { color: Color?, blur: number?, offset: vector? }

-- Options for `ui:rect`. With no `fill`, `stroke` or `shadow`, the box is filled white.
export type RectOptions = Placement & Boxed & {
    -- What fills the box.
    fill: Paint?,
    -- A soft shadow under the box.
    shadow: Shadow?,
    -- The outline's colour, none by default.
    stroke: Color?,
    -- The outline's width in pixels, 2 by default.
    stroke_width: number?,
    -- Rounds the corners by this many pixels, 0 by default.
    radius: number?,
}

-- How a picture's pixels spread when it's scaled. `"linear"` (the default) blends them, and `"nearest"`
-- keeps them hard. `"pixel"` keeps them hard but even, blending only along their edges, for pixel art.
export type Filter = "linear" | "nearest" | "pixel"

-- Options for `ui:image`. `filter` is for PNGs and sprites.
export type ImageOptions = Placement & Boxed & { radius: number?, filter: Filter? }

-- Options for `ui:sprite`. For a sprite from `sprite.auto`, `time` is how many seconds into the
-- animation it is, and the animation loops. `ui:sprite` redraws when that frame ends. For one from
-- `sprite.manual`, `frame` is which frame to draw, counting from 1. It wraps, so a counter that keeps
-- going up loops.
export type SpriteOptions = ImageOptions & { time: number?, frame: number? }

-- Options for `ui:bar`. `color` is the filled part's colour, white by default. The track behind it is
-- a faint copy of that colour.
export type BarOptions = Placement & Boxed & { color: Color? }

-- Options for `ui:graph`. `color` is the line's colour, white by default, and `fill` colours the area
-- under it. `min` and `max` are the values at the bottom and top, and default to the lowest and highest
-- values.
export type GraphOptions = Placement & Boxed & { color: Color?, fill: Color?, min: number?, max: number? }

-- The options of `ui:row`, `ui:column` and `ui:stack`. `ui:group` takes them too, along with its own.
export type ContainerOptions = Placement & Pinned & {
    -- At the top level, `"fit"` makes it as big as its contents. By default it's the whole widget or
    -- drawing area.
    size: (number | vector | "fit")?,
    -- Pixels between children, 0 by default.
    gap: number?,
    -- Space inside the container's edges: one number for every side, or each side on its own.
    padding: (number | { top: number?, right: number?, bottom: number?, left: number? })?,
    -- How children line up across the container.
    align: ("start" | "center" | "end" | "stretch")?,
    -- How children spread out along the container.
    justify: ("start" | "center" | "end" | "between" | "around" | "evenly")?,
    -- A background behind the children, none by default.
    fill: Paint?,
    -- A soft shadow under the container.
    shadow: Shadow?,
    -- The outline's colour, none by default.
    stroke: Color?,
    -- The outline's width in pixels, 2 by default.
    stroke_width: number?,
    -- Rounds the corners by this many pixels, 0 by default.
    radius: number?,
}

-- Options for `ui:group`: what a group does to what's drawn in it, as one layer. `alpha` goes from 0
-- to 1. `rotate` (in degrees clockwise) and `scale` both work about the group's centre. `clip` keeps only
-- what's inside its box.
export type GroupOptions = ContainerOptions & { alpha: number?, rotate: number?, scale: number?, clip: boolean? }

-- What `ui:box`'s `draw` function gets.
export type Box = { size: vector }

-- Options for `ui:arc`. `width` is the arc's thickness in pixels, 6 by default. `color` is white by
-- default.
export type ArcOptions = { width: number?, color: Color? }

-- A shape to draw with `ui:path`, built once. Each call adds to it and returns it, so calls chain.
-- Points are vectors. Angles are degrees clockwise from 12 o'clock, as `ui:arc` takes them.
declare extern type Path with
    -- Starts a new outline at `point`.
    function move(self, point: vector): Path
    -- Adds a straight line to `point`.
    function line(self, point: vector): Path
    -- Adds a curve to `point`, bending toward `control`.
    function quad(self, control: vector, point: vector): Path
    -- Adds a curve to `point`, bending toward two control points, `a` and `b`.
    function cubic(self, a: vector, b: vector, point: vector): Path
    -- Adds part of a circle, from angle `from` to angle `to`. It joins on with a line, or starts there
    -- on an empty path.
    function arc(self, center: vector, r: number, from: number, to: number): Path
    -- Goes back to where the outline started.
    function close(self): Path
end

-- Makes shapes for `ui:path`.
declare path: {
    -- An empty path, to build with `move`, `line` and the rest.
    new: () -> Path,
    -- A circle around `center`.
    circle: (center: vector, r: number) -> Path,
    -- A rectangle. `offset` is its top-left, `size` can be one number for a square, and `radius` rounds
    -- the corners.
    rect: (offset: vector, size: number | vector, radius: number?) -> Path,
    -- A polygon through three points or more: `{ p1, p2, p3, ... }`.
    polygon: (points: { vector }) -> Path,
    -- A path from SVG path data, such as an icon's `"M4 12 L12 4 Z"`.
    svg: (data: string) -> Path,
}

-- An animation from a `.sprite.json`, played by its frames' delays: `ui:sprite(run, { time = t })`.
declare extern type Sprite with
    -- How many frames it has.
    frames: number
    -- Seconds for one loop.
    duration: number
    -- Frame `n`'s delay in seconds.
    function delay(self, n: number): number
    -- The frame shown `t` seconds in.
    function frame(self, t: number): number
    -- Starts the next lookup at the frame shown `t` seconds in (0 by default), such as when the
    -- animation restarts.
    function reset(self, t: number?): ()
end

-- A `.sprite.json`'s frames, drawn one at a time as the script picks: `ui:sprite(walk, { frame = n })`.
declare extern type ManualSprite with
    -- How many frames it has.
    frames: number
    -- Seconds for one loop.
    duration: number
    -- Frame `n`'s delay in seconds.
    function delay(self, n: number): number
end

-- Makes sprites from a `.sprite.json` in `script.resources`.
declare sprite: {
    -- A sprite that plays by itself: `ui:sprite` picks the frame from its `time`.
    auto: (sprite: SpriteResource) -> Sprite,
    -- A sprite whose frames the script picks.
    manual: (sprite: SpriteResource) -> ManualSprite,
}

-- Options for `ui:path`: a fill, a stroke or both. Strokes have round joins and caps.
export type PathOptions = Placement & Boxed & {
    -- What fills the shape, by the nonzero rule.
    fill: Paint?,
    -- The outline's colour.
    stroke: Color?,
    -- The outline's width in pixels, 1 by default.
    stroke_width: number?,
    -- The part of the path's own coordinates that's fitted to its box. Without one, the path's
    -- coordinates are the box's own pixels.
    viewbox: { offset: vector?, size: number | vector }?,
}

-- What widgets and key effects draw with: the `ui` that `script.on_draw`'s and `script.on_draw_press`'s
-- callbacks get. It only draws inside those callbacks.
declare extern type Ui with
    -- The size of the box being drawn in: the widget, the drawing area, or `ui:box`'s box.
    size: vector

    -- Draws one line of text, or more with `overflow = "wrap"`.
    function text(self, text: string, options: TextOptions?): ()
    -- Draws a box, filled white unless it's given a `fill`, a `stroke` or a `shadow`.
    function rect(self, options: RectOptions?): ()
    -- Draws a bar filled from the left. `fraction` goes from 0 to 1 and is kept in that range.
    function bar(self, fraction: number, options: BarOptions?): ()
    -- Draws a line through `values`, spread evenly from left to right.
    function graph(self, values: { number }, options: GraphOptions?): ()
    -- Draws an `.svg` or `.png`, as in `ui:image(script.resources.icons.dot, ...)`.
    function image(self, image: Resource, options: ImageOptions?): ()
    -- Draws a sprite's frame, placed and sized like an image: `ui:sprite(run, { time = t })` or
    -- `ui:sprite(walk, { frame = n })`.
    function sprite(self, sprite: Sprite | ManualSprite, options: SpriteOptions?): ()
    -- Draws part of a circle, from angle `from` to angle `to`. Angles are degrees, clockwise from
    -- 12 o'clock.
    function arc(self, center: vector, r: number, from: number, to: number, options: ArcOptions?): ()
    -- Draws a path from the `path` table, filled by the nonzero rule, stroked, or both.
    function path(self, shape: Path, options: PathOptions?): ()

    -- Lays out children from left to right, in the order `build` draws them.
    function row(self, options: ContainerOptions?, build: () -> ()): ()
    -- Lays out children from top to bottom, in the order `build` draws them.
    function column(self, options: ContainerOptions?, build: () -> ()): ()
    -- Layers children in one box.
    function stack(self, options: ContainerOptions?, build: () -> ()): ()
    -- A stack whose contents are faded, turned, scaled or clipped together.
    function group(self, options: GroupOptions?, build: () -> ()): ()
    -- A box that's laid out like the others but drawn by hand. Inside `draw`, (0, 0) is the box's
    -- top-left and `ui.size` is its size.
    function box(self, options: Placement?, draw: (box: Box) -> ()): ()
end
