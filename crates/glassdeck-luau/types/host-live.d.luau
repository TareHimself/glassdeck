-- Pictures from `host.luau` to `keyboard.luau`. A layer's `host.luau` doesn't have this.

-- Sends pictures to `keyboard.luau`, which draws them with `live.resource(name)`. Each name shows the newest
-- picture sent with it.
declare live: {
    -- Sends a PNG of at most 1 MB under `name`. `image.fit` and `image.fill` make one.
    put: (name: string, png: string) -> (),
    -- Takes the one called `name` off the keyboard, so `live.resource(name)` draws nothing until the next
    -- `put`.
    clear: (name: string) -> (),
}
