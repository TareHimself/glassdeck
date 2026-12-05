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
    -- the width; "fit" by default
    w: Length?,
    -- the height; "fit" by default
    h: Length?,
    -- its share of the spare room along its row or column; 0 by default, so it keeps its size
    grow: number?,
    -- "absolute" takes it out of the row or column and pins it by left, top, right and bottom
    position: "absolute"?,
    -- pixels from the container's left edge
    left: number?,
    -- pixels from the container's top edge
    top: number?,
    -- pixels from the container's right edge
    right: number?,
    -- pixels from the container's bottom edge
    bottom: number?,
}

-- At the top level, text without a size is as big as it measures, its pivot at offset; with a size it
-- fits in that box, and align and overflow say how
export type TextOptions = Placement & Pinned & {
    -- the box the text fits in, which align and overflow need; one number for a square
    size: (number | vector)?,
    -- pixels, 16 by default, or "fill": the largest that fits the text's box
    font_size: (number | "fill")?,
    -- hex, white by default
    color: string?,
    -- "left", "center" or "right", within the text's box
    align: ("left" | "center" | "right")?,
    -- "ellipsis" (the default) cuts it with "…"; "shrink" scales it down, to min_font_size; "wrap" breaks
    -- it onto more lines, at most lines or as many as fit; "scroll" pans it back and forth; "clip" cuts it off
    overflow: ("ellipsis" | "shrink" | "wrap" | "scroll" | "clip")?,
    -- with "shrink": the smallest it gets, cut with "…" below that; no limit by default
    min_font_size: number?,
    -- with "wrap": at most this many lines; as many as fit by default
    lines: number?,
    -- a multiple of font_size; 1.2 by default
    line_height: number?,
    -- with "scroll": pixels per second, 30 by default
    speed: number?,
    -- with "scroll": seconds it waits at each end, 1.5 by default
    pause: number?,
    -- a .ttf or .otf the package bundles, from script.resources; the built-in font otherwise
    font: Resource?,
}

-- A soft shadow under the box: half-transparent black, 8 pixels of blur, not moved, unless given
export type Shadow = { color: string?, blur: number?, offset: vector? }

-- ui:rect's options. With no fill, stroke or shadow, it's filled white
export type RectOptions = Placement & Boxed & {
    -- what fills the box
    fill: Paint?,
    -- a soft shadow under it
    shadow: Shadow?,
    -- the outline's colour, as hex; none by default
    stroke: string?,
    -- the outline's width in pixels, 2 by default
    stroke_width: number?,
    -- rounds the corners, in pixels; 0 by default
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

-- ui:bar's options: color is the filled part's, as hex, white by default; the track behind it is a faint
-- copy of it
export type BarOptions = Placement & Boxed & { color: string? }

-- ui:graph's options: color is the line's, as hex, white by default; fill colours the area under it;
-- min and max are the values at the bottom and top, the lowest and highest values by default
export type GraphOptions = Placement & Boxed & { color: string?, fill: string?, min: number?, max: number? }

-- The options of ui:row, ui:column and ui:stack, and ui:group's with its own
export type ContainerOptions = Placement & Pinned & {
    -- at the top level: "fit" for as big as its contents, the whole widget or drawing area by default
    size: (number | vector | "fit")?,
    -- pixels between children, 0 by default
    gap: number?,
    -- every side, or each one
    padding: (number | { top: number?, right: number?, bottom: number?, left: number? })?,
    -- across the container
    align: ("start" | "center" | "end" | "stretch")?,
    -- along it
    justify: ("start" | "center" | "end" | "between" | "around" | "evenly")?,
    -- a background behind the children; none by default
    fill: Paint?,
    -- a soft shadow under it
    shadow: Shadow?,
    -- the outline's colour, as hex; none by default
    stroke: string?,
    -- the outline's width in pixels, 2 by default
    stroke_width: number?,
    -- rounds the corners, in pixels; 0 by default
    radius: number?,
}

-- What a group does to what's drawn in it, as one layer: alpha 0 to 1, rotate in degrees clockwise and
-- scale both about the group's centre, and clip to keep only what's inside its box
export type GroupOptions = ContainerOptions & { alpha: number?, rotate: number?, scale: number?, clip: boolean? }

-- What ui:box's draw function gets
export type Box = { size: vector }

-- ui:arc's options: width is its thickness in pixels, 6 by default; color is hex, white by default
export type ArcOptions = { width: number?, color: string? }

-- A shape to draw with ui:path, built once: each call adds to it and returns it, so calls chain.
-- Points are vectors. Angles are degrees clockwise from 12 o'clock, as ui:arc takes them.
declare extern type Path with
    -- starts a new outline at the point
    function move(self, point: vector): Path
    -- a straight line to the point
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

-- Shapes for ui:path
declare path: {
    -- an empty path, to build with move, line and the rest
    new: () -> Path,
    -- a circle around center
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
    -- how many frames it has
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
    -- how many frames it has
    frames: number
    -- seconds for one loop
    duration: number
    -- frame n's delay in seconds
    function delay(self, n: number): number
end

-- Sprites from a .sprite.json in script.resources
declare sprite: {
    -- plays by itself: ui:sprite picks the frame from its time
    auto: (sprite: SpriteResource) -> Sprite,
    -- the script picks each frame
    manual: (sprite: SpriteResource) -> ManualSprite,
}

-- ui:path's options: a fill, a stroke or both. Strokes have round joins and caps
export type PathOptions = Placement & Boxed & {
    -- what fills the shape, by the nonzero rule
    fill: Paint?,
    -- the outline's colour, as hex
    stroke: string?,
    -- the outline's width in pixels, 1 by default
    stroke_width: number?,
    -- the part of the path's own coordinates fitted to its box; without one, the box's own pixels
    viewbox: { offset: vector?, size: number | vector }?,
}

-- What widgets and key effects draw with: the ui that script.on_draw's and script.on_draw_press's
-- callbacks get. It draws only inside them.
declare extern type Ui with
    -- the box being drawn in: the widget, the drawing area, or ui:box's box
    size: vector

    -- one line of text, or more with overflow = "wrap"
    function text(self, text: string, options: TextOptions?): ()
    -- a box, filled white unless it's given a fill, a stroke or a shadow
    function rect(self, options: RectOptions?): ()
    -- a bar filled from the left: fraction from 0 to 1, kept in that range
    function bar(self, fraction: number, options: BarOptions?): ()
    -- a line through the values, spread evenly from left to right
    function graph(self, values: { number }, options: GraphOptions?): ()
    -- an .svg or .png: ui:image(script.resources.icons.dot, ...)
    function image(self, image: Resource, options: ImageOptions?): ()
    -- a sprite's frame, placed and sized like an image: ui:sprite(run, { time = t }) or ui:sprite(walk, { frame = n })
    function sprite(self, sprite: Sprite | ManualSprite, options: SpriteOptions?): ()
    -- degrees, clockwise from 12 o'clock
    function arc(self, center: vector, r: number, from: number, to: number, options: ArcOptions?): ()
    -- a path from the path table, filled with the nonzero rule, stroked, or both
    function path(self, shape: Path, options: PathOptions?): ()

    -- children left to right, in the order build draws them
    function row(self, options: ContainerOptions?, build: () -> ()): ()
    -- children top to bottom, in the order build draws them
    function column(self, options: ContainerOptions?, build: () -> ()): ()
    -- children layered in one box
    function stack(self, options: ContainerOptions?, build: () -> ()): ()
    -- a stack whose contents are faded, turned, scaled or clipped together
    function group(self, options: GroupOptions?, build: () -> ()): ()
    -- a laid out box, drawn by hand: inside draw, (0, 0) is the box's top-left and ui.size its size
    function box(self, options: Placement?, draw: (box: Box) -> ()): ()
end
