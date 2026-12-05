-- Drawing on the keyboard: the ui a widget's or a key effect's keyboard.luau draws with, and its paths
-- and sprites.
-- Colors are "#rrggbb" or "#rrggbbaa". Coordinates are local: (0, 0) is the top-left of what's being
-- drawn, a widget's rectangle or a key effect's drawing area. Points and sizes are vectors:
-- vector.create(x, y).
-- At the top level every call draws a box: its pivot sits at its offset. Inside ui:row, ui:column or
-- ui:stack the container places its children instead, and left, top, right and bottom need
-- position = "absolute".

-- Pixels, a share of the container like "50%", or "fit" (the default): the element's own size
export type Length = number | string

-- At the top level: the point of the box that sits at offset, (0, 0) by default. 0 is its top-left, 1 its
-- bottom-right and 0.5 its centre; one number for both ways, or a vector
export type Pinned = { offset: vector?, pivot: (number | vector)? }

-- At the top level: the box's width and height, or one number for both. The whole widget or drawing
-- area by default
export type Boxed = Pinned & { size: (number | vector)? }

-- How an element sits in its container: grow shares out the spare room along it, position = "absolute"
-- takes it out of the flow, pinned by left, top, right and bottom
export type Placement = {
    w: Length?,
    h: Length?,
    grow: number?,
    position: "absolute"?,
    left: number?,
    top: number?,
    right: number?,
    bottom: number?,
}

-- At the top level, text without a size is as big as it measures, its pivot at offset; with a size it
-- fits in that box, and align and overflow say how
export type TextOptions = Placement & Pinned & {
    size: (number | vector)?,
    -- pixels, 16 by default, or "fill": the largest that fits the text's box
    font_size: (number | "fill")?,
    color: string?,
    -- "left", "center" or "right", within the text's box
    align: ("left" | "center" | "right")?,
    -- "ellipsis" (the default) cuts it with "…"; "shrink" scales it down, to min_font_size; "wrap" breaks
    -- it onto more lines, at most lines or as many as fit; "scroll" pans it back and forth; "clip" cuts it off
    overflow: ("ellipsis" | "shrink" | "wrap" | "scroll" | "clip")?,
    min_font_size: number?,
    lines: number?,
    -- a multiple of font_size; 1.2 by default
    line_height: number?,
    -- pixels per second, 30 by default, and seconds held at each end, 1.5 by default
    speed: number?,
    pause: number?,
    -- a .ttf or .otf the package bundles, from script.resources; the built-in font otherwise
    font: Resource?,
}

-- A soft shadow under the box: half-transparent black, 8 pixels of blur, not moved, unless given
export type Shadow = { color: string?, blur: number?, offset: vector? }

export type RectOptions = Placement & Boxed & {
    fill: Paint?,
    shadow: Shadow?,
    stroke: string?,
    stroke_width: number?,
    radius: number?,
}

-- How a picture's pixels spread when it's scaled: "linear" (the default) blends them, "nearest" keeps
-- them hard, and "pixel" keeps them hard but even, blending only along their edges: for pixel art
export type Filter = "linear" | "nearest" | "pixel"

-- filter is for PNGs and sprites
export type ImageOptions = Placement & Boxed & { radius: number?, filter: Filter? }

-- time: for sprite.auto's, seconds into the animation, which loops; ui:sprite redraws when that frame ends.
-- frame: for sprite.manual's, which frame, counting from 1; it wraps, so a counter that keeps going up loops
export type SpriteOptions = ImageOptions & { time: number?, frame: number? }

export type BarOptions = Placement & Boxed & { color: string? }

-- fill: a color for the area under the line
export type GraphOptions = Placement & Boxed & { color: string?, fill: string?, min: number?, max: number? }

export type ContainerOptions = Placement & Pinned & {
    -- at the top level: "fit" for as big as its contents, the whole widget or drawing area by default
    size: (number | vector | "fit")?,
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

export type Box = { size: vector }

export type ArcOptions = { width: number?, color: string? }

-- A shape to draw with ui:path, built once: each call adds to it and returns it, so calls chain.
-- Points are vectors. Angles are degrees clockwise from 12 o'clock, as ui:arc takes them.
declare extern type Path with
    -- starts a new outline at the point
    function move(self, point: vector): Path
    function line(self, point: vector): Path
    -- a curve bending toward the control point
    function quad(self, control: vector, point: vector): Path
    -- a curve bending toward two control points
    function cubic(self, a: vector, b: vector, point: vector): Path
    -- around a circle from one angle to another; joins on with a line, or starts there on an empty path
    function arc(self, center: vector, r: number, from: number, to: number): Path
    -- back to where the outline started
    function close(self): Path
end

declare path: {
    new: () -> Path,
    circle: (center: vector, r: number) -> Path,
    -- offset is the top-left; size one number for a square; radius rounds the corners
    rect: (offset: vector, size: number | vector, radius: number?) -> Path,
    -- three points or more: { p1, p2, p3, ... }
    polygon: (points: { vector }) -> Path,
    -- SVG path data, such as an icon's "M4 12 L12 4 Z"
    svg: (data: string) -> Path,
}

-- An animation from a .sprite.json, played by its frames' delays: ui:sprite(run, { time = t })
declare extern type Sprite with
    frames: number
    -- seconds for one loop
    duration: number
    -- frame n's delay in seconds
    function delay(self, n: number): number
    -- the frame shown t seconds in
    function frame(self, t: number): number
    -- starts the next lookup at the frame shown t seconds in (default 0), such as when it restarts
    function reset(self, t: number?): ()
end

-- A .sprite.json's frames, drawn one at a time as the script picks: ui:sprite(walk, { frame = n })
declare extern type ManualSprite with
    frames: number
    duration: number
    function delay(self, n: number): number
end

declare sprite: {
    auto: (sprite: SpriteResource) -> Sprite,
    manual: (sprite: SpriteResource) -> ManualSprite,
}

-- viewbox: the part of the path's own coordinates fitted to its box; without one, the box's own pixels.
-- stroke_width is in pixels; strokes have round joins and caps.
export type PathOptions = Placement & Boxed & {
    fill: Paint?,
    stroke: string?,
    stroke_width: number?,
    viewbox: { offset: vector?, size: number | vector }?,
}

declare extern type Ui with
    -- the box being drawn in: the widget, the drawing area, or ui:box's box
    size: vector

    -- Drawing, only inside script.on_draw (widgets) or script.on_draw_press (key effects)
    function text(self, text: string, options: TextOptions?): ()
    function rect(self, options: RectOptions?): ()
    function bar(self, fraction: number, options: BarOptions?): ()
    function graph(self, values: { number }, options: GraphOptions?): ()
    -- an .svg or .png: ui:image(script.resources.icons.dot, ...)
    function image(self, image: Resource, options: ImageOptions?): ()
    -- a sprite's frame, placed and sized like an image: ui:sprite(run, { time = t }) or ui:sprite(walk, { frame = n })
    function sprite(self, sprite: Sprite | ManualSprite, options: SpriteOptions?): ()
    -- degrees, clockwise from 12 o'clock
    function arc(self, center: vector, r: number, from: number, to: number, options: ArcOptions?): ()
    -- a path from the path table, filled with the nonzero rule, stroked, or both
    function path(self, shape: Path, options: PathOptions?): ()

    -- Containers: children run inside build and are placed in call order
    function row(self, options: ContainerOptions?, build: () -> ()): ()
    function column(self, options: ContainerOptions?, build: () -> ()): ()
    -- children layered in one box
    function stack(self, options: ContainerOptions?, build: () -> ()): ()
    -- a stack whose contents are faded, turned, scaled or clipped together
    function group(self, options: GroupOptions?, build: () -> ()): ()
    -- a laid out box, drawn by hand: inside draw, (0, 0) is the box's top-left and ui.size its size
    function box(self, options: Placement?, draw: (box: Box) -> ()): ()
end
