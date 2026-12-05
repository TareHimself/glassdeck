-- A widget's `keyboard.luau`. It runs on the keyboard and draws in the widget's own rectangle.
-- You register callbacks on the `script` table it's given, as in `script.on_draw(function(ui) ... end)`,
-- and the script keeps its state in its own locals.
-- It draws with the `Ui` that `script.on_draw`'s callback gets.

-- The `script` table of a widget. Register each callback once: a second call is an error.
declare extern type Widget extends OptionsEvent with
    -- Draws the widget, with the only `Ui` there is. Every widget must register one.
    on_draw: (callback: (ui: Ui) -> ()) -> ()
    -- Calls `callback` with the new `size` when the widget is resized. The widget redraws after.
    on_resize: (callback: (size: vector) -> ()) -> ()
    -- Calls `callback` before a hot reload. What it returns is `script.saved` in the next run.
    on_unload: (callback: () -> any) -> ()
    -- What `script.on_unload` returned before the last hot reload, or `nil` on a fresh start.
    saved: any
    -- Calls `callback` every `seconds` seconds until the script stops, starting one interval from now.
    -- A script can have up to 64 timers.
    every: (seconds: number, callback: () -> ()) -> ()
    -- Runs `script.on_draw`'s callback again. Apart from starting and resizing, only this and
    -- `request_frame` do.
    redraw: () -> ()
    -- Calls `callback` once at the next screen refresh, then runs `script.on_draw`'s callback. Ask again
    -- to keep animating.
    request_frame: (callback: (dt: number) -> ()) -> ()
    -- The package's files for the keyboard, from the Resources tab, as tables.
    -- `script.resources.icons.rain` is `icons/rain.svg`.
    resources: KeyboardResources
end

-- This script, with its callbacks and its files.
declare script: Widget

-- Messages from `host.luau`, declared in `bridge.luau`. Listen for one with
-- `bridge.on_<message>(callback)`.
declare bridge: MessagesHeard

-- `host.bridge.<message>(value)` sends `host.luau` one of the messages in `bridge.luau`.
declare host: { bridge: MessagesSent }

-- Pictures `host.luau` sent with `live.put`. `live.resource(name)` draws nothing until it arrives. Names
-- are one word.
declare live: { resource: (name: string) -> Resource }
