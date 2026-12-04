-- Drawing on the keyboard: the ui a widget's or a key effect's keyboard.luau draws with, and its paths
-- and sprites.
-- Colors are "#rrggbb" or "#rrggbbaa". Coordinates are local: (0, 0) is the top-left of what's being
-- drawn, a widget's rectangle or a key effect's drawing area.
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

-- How a picture's pixels spread when it's scaled: "linear" (the default) blends them, "nearest" keeps
-- them hard, and "pixel" keeps them hard but even, blending only along their edges: for pixel art
export type Filter = "linear" | "nearest" | "pixel"

-- At the top level x, y, w and h default to the whole widget or drawing area. filter is for PNGs and sprites
export type ImageOptions = Placement & { radius: number?, filter: Filter? }

-- time: for sprite.auto's, seconds into the animation, which loops; ui:sprite redraws when that frame ends.
-- frame: for sprite.manual's, which frame, counting from 1; it wraps, so a counter that keeps going up loops
export type SpriteOptions = ImageOptions & { time: number?, frame: number? }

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

    -- Drawing, only inside script.on_draw (widgets) or script.on_draw_press (key effects)
    function text(self, text: string, options: TextOptions?): ()
    -- ui:rect(x, y, w, h, options) at the top level, ui:rect(options) in a container
    function rect(self, x: number | RectOptions?, y: number?, w: number?, h: number?, options: RectOptions?): ()
    function bar(self, fraction: number, options: BarOptions?): ()
    function graph(self, values: { number }, options: GraphOptions?): ()
    -- an .svg or .png: ui:image(script.resources.icons.dot, ...)
    function image(self, image: Resource, options: ImageOptions?): ()
    -- a sprite's frame, placed and sized like an image: ui:sprite(run, { time = t }) or ui:sprite(walk, { frame = n })
    function sprite(self, sprite: Sprite | ManualSprite, options: SpriteOptions?): ()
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
