-- A package's `host.luau`, which runs on your PC.

-- `script` in `host.luau`.
declare script: {
    -- The files under Host in the Resources tab. `script.resources.codes` is `codes.json`. These files stay
    -- on your PC.
    resources: HostResources,
    -- Calls `callback` when the package starts and whenever someone changes an option. `options` has a value
    -- for each option in `options.luau`, and `changed` has `true` for each one that changed.
    on_options: (callback: (options: Options, changed: Changed) -> ()) -> (),
    -- Calls `callback` when the keyboard is unplugged or plugged back in. It isn't called when the script
    -- starts. A script starts as if the keyboard were plugged in, and gets `false` straight away if it isn't.
    on_keyboard: (callback: (connected: boolean) -> ()) -> (),
    -- Calls `callback` each time a different app comes to the front of your PC, with its name as
    -- `system.focused_app()` gives it. It isn't called when the script starts: ask `system.focused_app()` then.
    on_focused_app: (callback: (app: string?) -> ()) -> (),
    -- Calls `callback` every `seconds` seconds until the script stops, starting one interval from now.
    -- A script can have up to 64 timers.
    every: (seconds: number, callback: () -> ()) -> (),
}

-- Messages from `keyboard.luau`, declared in `bridge.luau`. Listen for one with
-- `bridge.on_<message>(callback)`.
declare bridge: MessagesHeard

-- This package on the keyboard.
declare keyboard: {
    -- The files under Keyboard in the Resources tab.
    resources: KeyboardResources,
    -- Sends the keyboard a message, as in `keyboard.bridge.<message>(value)`.
    bridge: MessagesSent,
    -- Whether the keyboard is plugged in. Messages sent while it's unplugged are lost, except the newest
    -- value of each state.
    connected: () -> boolean,
}

-- Whether anything in a section of `changed` is `true`, as in `if any(changed.colours) then ... end`.
declare function any<T>(section: T): boolean

-- Sends pictures to `keyboard.luau`, which draws them with `live.resource(name)`. Each name shows the newest
-- picture sent with it.
declare live: {
    -- Sends a PNG of at most 1 MB under `name`. `image.fit` and `image.fill` make one.
    put: (name: string, png: string) -> (),
    -- Takes the one called `name` off the keyboard, so `live.resource(name)` draws nothing until the next
    -- `put`.
    clear: (name: string) -> (),
}

-- Shrinks pictures for `live.put`. `w` and `h` go up to 2048, and the picture you pass can be up to 4096
-- pixels on each side.
declare image: {
    -- Scales a PNG or JPEG to fit within `w` x `h`, keeping its shape, and returns it as a PNG.
    fit: (bytes: string, w: number, h: number) -> string,
    -- Scales and crops a PNG or JPEG to exactly `w` x `h`, keeping its shape, and returns it as a PNG.
    fill: (bytes: string, w: number, h: number) -> string,
}

-- What `media.current` returns.
export type NowPlaying = {
    -- The track's name, as the player reports it.
    title: string,
    -- Who made the track.
    artist: string,
    -- The album it's from.
    album: string,
    -- Whether it's playing. It's `false` while paused.
    playing: boolean,
    -- A number that changes whenever the track does.
    track: number,
    -- The cover art, usually a JPEG or PNG. Use `image.fit` or `image.fill` to send it with `live.put`.
    cover: string?,
    -- Seconds into the track, when the player reports it.
    position: number?,
    -- The track's length in seconds, when the player reports it.
    duration: number?,
}

-- Your PC's default speakers. Listening starts the first time a script calls `bands`, so the first call
-- returns silence. On a PC without speakers, each call is an error.
declare audio: {
    -- Loudness from 0 to 1 in `count` bands (1 to 64), evenly spaced in pitch from 40 Hz to 16 kHz.
    bands: (count: number) -> { number },
    -- The volume, from 0 to 1.
    volume: () -> number,
    -- Sets the volume, from 0 to 1. Anything else is an error.
    set_volume: (level: number) -> (),
    -- Whether the speakers are muted.
    muted: () -> boolean,
    -- Mutes or unmutes the speakers.
    set_muted: (muted: boolean) -> (),
}

-- Data this package keeps between runs, as JSON values by key, up to 1 MB in all. Every copy of the package
-- shares one store. It's saved a moment after it changes. In the app's preview, it's kept only while the
-- preview runs.
declare store: {
    -- What was set under `key`, or `nil`.
    get: (key: string) -> any,
    -- Sets `key` to `value`. Setting `nil` deletes it.
    set: (key: string, value: any) -> (),
}

-- What's playing on your PC, from Windows' media controls. `play_pause`, `next` and `previous` are errors
-- when nothing is playing, and a player can ignore them.
declare media: {
    -- The track that's playing or paused, or `nil` when nothing is.
    current: () -> NowPlaying?,
    -- Plays or pauses.
    play_pause: () -> (),
    -- Skips to the next track.
    next: () -> (),
    -- Goes back a track.
    previous: () -> (),
}

-- What `net.request` and `net.all` send.
export type Request = {
    -- The HTTP method, `"GET"` by default.
    method: ("GET" | "POST" | "PUT" | "PATCH" | "DELETE")?,
    -- The address, starting with `http://` or `https://`.
    url: string,
    -- Header names and values, as strings.
    headers: { [string]: string }?,
    -- Up to 1 MB. A GET or DELETE has none.
    body: string?,
    -- How long to wait in seconds, 10 by default and at most 30.
    timeout: number?,
}

-- The response, up to 4 MB.
export type Response = {
    -- Whether the status is a 2xx one.
    ok: boolean,
    -- The HTTP status, or 0 when the request failed.
    status: number,
    -- The headers, with their names in lower case.
    headers: { [string]: string },
    -- The bytes as they came, so `image.fill(response.body, ...)` works for pictures.
    body: string,
    -- Why the request failed, such as a timeout, a DNS error or a TLS error.
    error: string?,
}

-- A live connection from `net.websocket`. Listen with `socket.on_message(fn)` and send with
-- `socket:send(text)`.
export type Socket = {
    -- Calls `callback` with each message as text, up to 4 MB. A binary message comes as its bytes in a
    -- string.
    on_message: (callback: (text: string) -> ()) -> (),
    -- Calls `callback` once, when either side closes or the connection fails. A failure gives code 1006
    -- and the reason.
    on_close: (callback: (code: number, reason: string) -> ()) -> (),
    -- Sends a text message, up to 1 MB.
    send: (self: Socket, text: string) -> (),
    -- Closes the connection.
    close: (self: Socket) -> (),
}

-- HTTP and HTTPS requests. HTTP isn't encrypted, so others on the network can read it. Up to 10 redirects are
-- followed. A redirect to another site drops any header that could hold a password or key, and isn't followed
-- if it would resend the body, so you get the redirect response itself. Each call waits for the response, so
-- call it inside `script.every`, `bridge.on_<message>` or `script.on_options`. Other callbacks keep running
-- while it waits.
declare net: {
    -- Sends a GET request to `url`.
    get: (url: string) -> Response,
    -- Sends the request and waits for the response.
    request: (request: Request) -> Response,
    -- Sends all the requests at once, and returns the responses in the same order.
    all: (requests: { string | Request }) -> { Response },
    -- Opens a WebSocket to a `ws://` or `wss://` address. Up to 8 can be open at once, and they close when
    -- `host.luau` stops. If one drops, your script has to reconnect.
    websocket: (url: string, options: { headers: { [string]: string }? }?) -> Socket,
}

-- Turns JSON text into Luau values, and back.
declare json: {
    -- Reads JSON text. `null` reads as `nil`.
    decode: (text: string) -> any,
    -- Writes a value as JSON text. A table with keys 1 to n is an array, and any other is an object. An
    -- empty table is `{}`.
    encode: (value: any) -> string,
}
