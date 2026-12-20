-- Drawing on the keyboard, with `Ui`, paths and sprites.

-- A length in pixels, a share of the container such as `"50%"`, or `"fit"`, the default, for the element's
-- own size.
export type Length = number | string

-- Where a box goes at the top level. The box's `pivot` point is put at `offset`, and both are (0, 0) by
-- default. A pivot of 0 is the box's top-left, 1 its bottom-right and 0.5 its centre. Give one number for
-- both directions, or a vector.
export type Pinned = { read offset: vector?, read pivot: (number | vector)? }

-- A box's size at the top level, as a width and height, or one number for both. By default it's the
-- whole widget or drawing area.
export type Boxed = Pinned & { read size: (number | vector)? }

-- How an element is placed inside a row, column or stack.
export type Placement = {
    -- The width, `"fit"` by default.
    read w: Length?,
    -- The height, `"fit"` by default.
    read h: Length?,
    -- Its share of the spare room along its row or column. It's 0 by default, so it keeps its size.
    read grow: number?,
    -- Set to `"absolute"` to take it out of the row or column and pin it by `left`, `top`, `right` and
    -- `bottom`.
    read position: "absolute"?,
    -- Pixels from the container's left edge.
    read left: number?,
    -- Pixels from the container's top edge.
    read top: number?,
    -- Pixels from the container's right edge.
    read right: number?,
    -- Pixels from the container's bottom edge.
    read bottom: number?,
}

-- Options for `ui:text`. At the top level, text without a `size` takes the space it needs, with its pivot at
-- `offset`. With a `size`, it fits in that box, placed by `align` and `overflow`.
export type TextOptions = Placement & Pinned & {
    -- The box the text fits in, which `align` and `overflow` need. One number makes a square.
    read size: (number | vector)?,
    -- The text's size in pixels, 16 by default, or `"fill"` for the largest that fits the text's box.
    read font_size: (number | "fill")?,
    -- The text's colour, white by default.
    read color: Color?,
    -- Where the text sits in its box, `"left"`, `"center"` or `"right"`.
    read align: ("left" | "center" | "right")?,
    -- What happens when the text doesn't fit. `"ellipsis"` (the default) cuts it with "…". `"shrink"`
    -- scales it down, as far as `min_font_size`. `"wrap"` breaks it onto more lines, at most `lines` or
    -- as many as fit. `"scroll"` pans it back and forth. `"clip"` cuts it off.
    read overflow: ("ellipsis" | "shrink" | "wrap" | "scroll" | "clip")?,
    -- With `"shrink"`, the smallest the text gets. Below that, it's cut with "…". There's no limit by
    -- default.
    read min_font_size: number?,
    -- With `"wrap"`, the most lines it takes. By default, as many as fit.
    read lines: number?,
    -- The line height, as a multiple of `font_size`, 1.2 by default.
    read line_height: number?,
    -- With `"scroll"`, how fast it pans in pixels per second, 30 by default.
    read speed: number?,
    -- With `"scroll"`, how many seconds it waits at each end, 1.5 by default.
    read pause: number?,
    -- A `.ttf` or `.otf` font from `script.resources`. Without one, the text uses the built-in font.
    read font: Resource?,
}

-- A colour or a gradient, to fill a shape with.
export type Paint = Color | Gradient

-- A soft shadow under the box. By default it's half-transparent black, with 8 pixels of blur and no
-- offset.
export type Shadow = { read color: Color?, read blur: number?, read offset: vector? }

-- Options for `ui:rect`. With no `fill`, `stroke` or `shadow`, the box is filled white.
export type RectOptions = Placement & Boxed & {
    -- What fills the box.
    read fill: Paint?,
    -- A soft shadow under the box.
    read shadow: Shadow?,
    -- The outline's colour, none by default.
    read stroke: Color?,
    -- The outline's width in pixels, 2 by default.
    read stroke_width: number?,
    -- Rounds the corners by this many pixels, 0 by default.
    read radius: number?,
}

-- How a picture is scaled. `"linear"`, the default, blends pixels, and `"nearest"` keeps them hard. `"pixel"`
-- keeps them hard but even, blending only along their edges, for pixel art.
export type Filter = "linear" | "nearest" | "pixel"

-- Options for `ui:image`. `filter` is for PNGs and sprites. `tint` multiplies each pixel's colour, so a
-- white icon comes out in the tint's colour and a translucent tint fades the picture.
export type ImageOptions = Placement & Boxed & { read radius: number?, read filter: Filter?, read tint: Color? }

-- Options for `ui:sprite`. For a sprite from `sprite.auto`, `time` is how many seconds into the
-- animation it is, and the animation loops. `ui:sprite` redraws when that frame ends. For one from
-- `sprite.manual`, `frame` is which frame to draw, counting from 1. It wraps, so a counter that keeps
-- going up loops.
export type SpriteOptions = ImageOptions & { read time: number?, read frame: number? }

-- Options for `ui:bar`. `color` is the filled part's colour, white by default. The track behind it is
-- a faint copy of that colour.
export type BarOptions = Placement & Boxed & { read color: Color? }

-- Options for `ui:graph`. `color` is the line's colour, white by default, and `fill` colours the area
-- under it. `min` and `max` are the values at the bottom and top, and default to the lowest and highest
-- values.
export type GraphOptions = Placement & Boxed & { read color: Color?, read fill: Color?, read min: number?, read max: number? }

-- The options of `ui:row`, `ui:column` and `ui:stack`. `ui:group` takes them too, along with its own.
export type ContainerOptions = Placement & Pinned & {
    -- At the top level, `"fit"` makes it as big as its contents. By default it's the whole widget or
    -- drawing area.
    read size: (number | vector | "fit")?,
    -- Pixels between children, 0 by default.
    read gap: number?,
    -- Space inside the container's edges, as one number for every side, or each side on its own.
    read padding: (number | { read top: number?, read right: number?, read bottom: number?, read left: number? })?,
    -- How children line up across the container.
    read align: ("start" | "center" | "end" | "stretch")?,
    -- How children spread out along the container.
    read justify: ("start" | "center" | "end" | "between" | "around" | "evenly")?,
    -- A background behind the children, none by default.
    read fill: Paint?,
    -- A soft shadow under the container.
    read shadow: Shadow?,
    -- The outline's colour, none by default.
    read stroke: Color?,
    -- The outline's width in pixels, 2 by default.
    read stroke_width: number?,
    -- Rounds the corners by this many pixels, 0 by default.
    read radius: number?,
}

-- Options for `ui:group`, which apply to everything drawn in the group as one layer. `alpha` goes from 0 to
-- 1. `rotate`, in degrees clockwise, and `scale` both work around the group's centre. `clip` keeps only
-- what's inside its box.
export type GroupOptions = ContainerOptions & { read alpha: number?, read rotate: number?, read scale: number?, read clip: boolean? }

-- What `ui:box` passes to its `draw` function.
export type Box = { read size: vector }

-- Options for `ui:arc`. `width` is the arc's thickness in pixels, 6 by default. `color` is white by
-- default.
export type ArcOptions = { read width: number?, read color: Color? }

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
    -- A polygon through three points or more, as in `{ p1, p2, p3 }`.
    polygon: (points: { vector }) -> Path,
    -- A path from SVG path data, such as an icon's `"M4 12 L12 4 Z"`.
    svg: (data: string) -> Path,
}

-- A sprite drawn by time, from `sprite.auto`. Draw it with `ui:sprite(run, { time = t })`.
declare extern type Sprite with
    -- How many frames it has.
    frames: number
    -- Seconds for one loop.
    duration: number
    -- Frame `n`'s delay in seconds.
    function delay(self, n: number): number
    -- The frame shown `t` seconds in.
    function frame(self, t: number): number
    -- Makes finding frames faster after the animation jumps back to `t` seconds (0 by default), such as
    -- when it restarts. What's drawn is the same either way.
    function reset(self, t: number?): ()
end

-- A sprite drawn by frame number, from `sprite.manual`. Draw it with `ui:sprite(walk, { frame = n })`.
declare extern type ManualSprite with
    -- How many frames it has.
    frames: number
    -- Seconds for one loop.
    duration: number
    -- Frame `n`'s delay in seconds.
    function delay(self, n: number): number
end

-- Makes sprites you can draw from the sprites in `script.resources`.
declare sprite: {
    -- A sprite drawn by time. `ui:sprite` draws the frame for its `time`.
    auto: (sprite: SpriteResource) -> Sprite,
    -- A sprite drawn by frame number, with `ui:sprite`'s `frame`.
    manual: (sprite: SpriteResource) -> ManualSprite,
}

-- Options for `ui:path`, which can have a fill, a stroke or both. Strokes have round joins and caps.
export type PathOptions = Placement & Boxed & {
    -- What fills the shape, by the nonzero rule.
    read fill: Paint?,
    -- The outline's colour.
    read stroke: Color?,
    -- The outline's width in pixels, 1 by default.
    read stroke_width: number?,
    -- The part of the path's own coordinates that's fitted to its box. Without one, the path's
    -- coordinates are the box's own pixels.
    read viewbox: { read offset: vector?, read size: number | vector }?,
}

-- What widgets and key effects draw with. It's the `ui` passed to the `script.on_draw` and
-- `script.on_draw_press` callbacks, and it only draws inside them. (0, 0) is the top-left of the widget or
-- the press's area. Points and sizes are vectors, made with `vector.create(x, y)`, and colours are `Color`
-- values.
-- A call at the top level draws a box placed by its `offset` and `pivot`. Inside `ui:row`, `ui:column` or
-- `ui:stack`, the container places it instead, and `left`, `top`, `right` and `bottom` only work with
-- `position = "absolute"`.
declare extern type Ui with
    -- The size of the box being drawn in, which is the widget, the press's area, or a `ui:box`.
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
    -- Draws a sprite's frame, placed and sized like an image, as in `ui:sprite(run, { time = t })` or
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
