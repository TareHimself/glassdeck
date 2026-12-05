-- A package's `host.luau` runs on the host (the machine running glassdeckd). It and `keyboard.luau`
-- send each other messages over `bridge`.

-- This script: what it does when things happen to it, and its files.
declare script: {
    -- The package's files for the host, from the Resources tab, as tables. `script.resources.codes` is
    -- `codes.json`. These files stay on the host.
    resources: HostResources,
    -- Calls `callback` when the package starts and whenever the user changes an option. `Options` and
    -- `Changed` are made from `options.luau`, and are empty when the package has none.
    on_options: (callback: (options: Options, changed: Changed) -> ()) -> (),
    -- Calls `callback` when the keyboard comes or goes: it was unplugged, it's back, or glassdeckd
    -- restarted. It isn't called at start. A script starts as if the keyboard were there, and hears
    -- `false` at once if it isn't.
    on_keyboard: (callback: (connected: boolean) -> ()) -> (),
    -- Calls `callback` every `seconds` seconds until the script stops, starting one interval from now.
    -- A script can have up to 64 timers.
    every: (seconds: number, callback: () -> ()) -> (),
}

-- Messages from `keyboard.luau`, declared in `bridge.luau`. Listen for one with
-- `bridge.on_<message>(callback)`.
declare bridge: MessagesHeard

-- This package on the keyboard.
declare keyboard: {
    -- The package's files for the keyboard, from the Resources tab, as tables.
    resources: KeyboardResources,
    -- Sends it a message: `keyboard.bridge.<message>(value)`.
    bridge: MessagesSent,
    -- Whether the keyboard is there now. Messages sent while it's away are dropped, except each
    -- message's latest state.
    connected: () -> boolean,
}

-- Whether anything in a section of `changed` is `true`, as in `if any(changed.colours) then ... end`.
declare function any<T>(section: T): boolean

-- Pictures for `keyboard.luau`, which draws them with `live.resource(name)`. Each name shows the
-- newest picture sent under it.
declare live: {
    -- Sends a PNG of at most 1 MB under `name`. `image.fit` and `image.fill` make one.
    put: (name: string, png: string) -> (),
    -- Takes the one called `name` off the keyboard, so `live.resource(name)` draws nothing until the next
    -- `put`.
    clear: (name: string) -> (),
}

-- Makes pictures small for `live.put`, so the keyboard only reads small PNGs. `w` and `h` go up to
-- 2048, and it reads pictures up to 4096 on each side.
declare image: {
    -- Scales a PNG or JPEG to fit within `w` x `h`, keeping its shape, and gives it back as a PNG.
    fit: (bytes: string, w: number, h: number) -> string,
    -- Scales and crops a PNG or JPEG to exactly `w` x `h`, keeping its shape, and gives it back as a PNG.
    fill: (bytes: string, w: number, h: number) -> string,
}

-- What `media.current` gives.
export type NowPlaying = {
    -- The track's name, as the player gives it.
    title: string,
    -- Who made the track.
    artist: string,
    -- The album it's from.
    album: string,
    -- Whether it's playing: `false` while it's paused.
    playing: boolean,
    -- A number that changes whenever the track does.
    track: number,
    -- The cover as the player gave it, usually a JPEG or PNG. `image.fit` makes it fit for `live.put`.
    cover: string?,
    -- Seconds into the track, when the player says.
    position: number?,
    -- The track's length in seconds, when the player says.
    duration: number?,
}

-- The PC's default speakers, and what they're playing. Listening starts the first time a script asks,
-- so the first answer is silence. On a machine without speakers, each call is an error that says so.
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

-- What this package keeps between runs: JSON values by key, up to 1 MB in all. Copies of the package
-- share one store. glassdeckd saves it a moment after it changes. The app's previews keep it only while
-- they run.
declare store: {
    -- What was set under `key`, or `nil`.
    get: (key: string) -> any,
    -- Sets `key` to `value`. Setting `nil` deletes it.
    set: (key: string, value: any) -> (),
}

-- What the PC is playing, from Windows' media controls. `play_pause`, `next` and `previous` ask the
-- player. Each is an error when nothing is playing, and a player that refuses says so in the log.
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

-- What came back, up to 4 MB.
export type Response = {
    -- Whether the status is a 2xx one.
    ok: boolean,
    -- The HTTP status, or 0 when nothing answered.
    status: number,
    -- The headers, with their names in lower case.
    headers: { [string]: string },
    -- The bytes as they came, so `image.fill(response.body, ...)` works for pictures.
    body: string,
    -- Why nothing answered, such as a timeout, DNS or TLS.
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

-- HTTP and HTTPS requests. HTTP isn't encrypted, so others on the network can read it. Up to 10
-- redirects are followed. A redirect to another site leaves out every header that could be a password
-- or key, and never resends a body: when it would, that response comes back as it is. Each call waits,
-- so use it inside `script.every`, `bridge.on_<message>` and `script.on_options`. Other callbacks keep
-- running meanwhile.
declare net: {
    -- Sends a GET request to `url`.
    get: (url: string) -> Response,
    -- Sends the request and waits for the answer.
    request: (request: Request) -> Response,
    -- Sends all the requests at once, and gives the responses in the same order.
    all: (requests: { string | Request }) -> { Response },
    -- Opens a WebSocket to a `ws://` or `wss://` address. Up to 8 can be open at once, and they close when
    -- `host.luau` stops. Reconnecting is the script's job.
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
