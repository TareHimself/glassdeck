-- keyboard.luau: runs on the keyboard, draws in the widget's own rectangle.
-- Callbacks are registered on the injected `script` table, script.on.draw(function(ui) ... end), and the
-- script keeps its state in its own locals.
-- It draws with drawing.d.luau's ui.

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
