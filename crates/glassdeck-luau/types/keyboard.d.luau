-- A widget's `keyboard.luau`. It runs on the keyboard and draws in the widget's box.

-- Each `on_` function can only be called once, and a second call is an error.
declare extern type Widget extends OptionsEvent with
    -- Calls `callback` to draw the widget, with a `Ui` to draw with. Every widget has to call this.
    on_draw: (callback: (ui: Ui) -> ()) -> ()
    -- Calls `callback` with the new `size` when the widget is resized. The widget redraws after.
    on_resize: (callback: (size: vector) -> ()) -> ()
    -- Calls `callback` before the widget restarts after an update. What it returns is `script.saved` when the
    -- widget starts again.
    on_unload: (callback: () -> any) -> ()
    -- What the `script.on_unload` callback returned before the widget restarted, or `nil` after a fresh
    -- start, like when the keyboard restarts.
    saved: any
    -- Calls `callback` every `seconds` seconds until the script stops, starting one interval from now.
    -- A script can have up to 64 timers.
    every: (seconds: number, callback: () -> ()) -> ()
    -- Draws the widget again. Apart from starting and resizing, the widget only redraws when you call this or
    -- `request_frame`.
    redraw: () -> ()
    -- Calls `callback` once at the next screen refresh, then draws the widget. Call it again each frame to
    -- keep animating.
    request_frame: (callback: (dt: number) -> ()) -> ()
    -- The files under Keyboard in the Resources tab. `script.resources.icons.rain` is `icons/rain.svg`.
    resources: KeyboardResources
end

-- `script` in a widget's `keyboard.luau`, for drawing, redrawing, timers and the widget's files.
declare script: Widget

-- Messages from `host.luau`, declared in `bridge.luau`. Listen for one with
-- `bridge.on_<message>(callback)`.
declare bridge: MessagesHeard

-- `host.bridge.<message>(value)` sends `host.luau` one of the messages in `bridge.luau`.
declare host: { bridge: MessagesSent }

-- Pictures that `host.luau` sends with `live.put`. Drawing `live.resource(name)` shows nothing until the
-- first picture with that name arrives. Names are one word.
declare live: { resource: (name: string) -> Resource }
