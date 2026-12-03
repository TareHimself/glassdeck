-- host.luau: runs on the host (the machine running glassdeckd) and talks to its keyboard half over bridge.

-- This script: what it does when things happen to it, and its files
declare script: {
    -- assets/host/ as tables: script.resources.codes is codes.json (see resources.d.luau); stays on the host
    resources: HostResources,
    -- a file in assets/host/ by a path built while running
    resource: (name: string) -> Resource,
    -- Called when the package starts and whenever the user changes an option. Options and Changed
    -- come from options.luau (empty when the package has none); see options.d.luau.
    on_options: (callback: (options: Options, changed: Changed) -> ()) -> (),
    -- Called when the keyboard comes or goes: unplugged, back, or glassdeckd restarted. Not called
    -- at start; a script starts as if the keyboard were there and hears false at once if it isn't.
    on_keyboard: (callback: (connected: boolean) -> ()) -> (),
    every: (seconds: number, callback: () -> ()) -> (),
}

-- Messages from the keyboard half (bridge.luau): bridge.on_<message>(callback)
declare bridge: MessagesHeard

-- The keyboard half: its files (assets/keyboard/), keyboard.bridge.<message>(value) to send it one,
-- and whether it's there now (sends while it's away are dropped, except each message's latest state)
declare keyboard: {
    resources: KeyboardResources,
    resource: (name: string) -> Resource,
    bridge: MessagesSent,
    connected: () -> boolean,
}

-- Whether anything in a section of changed is true: if any(changed.colours) then ... end
declare function any<T>(section: T): boolean

-- sRGB from 0 to 1, as r, g, b, a in a vector (Luau's checker knows only 3-wide vector.create, so build colours here)
export type Color = vector

-- Resources for the keyboard half, drawn there with live.resource(name). Latest wins per name.
declare live: {
    -- a PNG of at most 1 MB; image.fit and image.fill make one
    put: (name: string, png: string) -> (),
    clear: (name: string) -> (),
}

declare image: {
    -- a PNG or JPEG scaled to fit within w x h, keeping its shape, as a PNG
    fit: (bytes: string, w: number, h: number) -> string,
    -- a PNG or JPEG scaled and cropped to exactly w x h, keeping its shape, as a PNG
    fill: (bytes: string, w: number, h: number) -> string,
}

export type NowPlaying = {
    title: string,
    artist: string,
    album: string,
    playing: boolean,
    -- changes whenever the track does
    track: number,
    -- the cover as the player gave it (usually JPEG or PNG); image.fit makes it fit for live.put
    cover: string?,
    -- seconds into the track, and its length, when the player says
    position: number?,
    duration: number?,
}

-- What the speakers are playing. Listening starts the first time a script asks, so the first answer is silence.
-- The PC's default speakers. On a machine without them, each call is an error that says so.
declare audio: {
    -- loudness from 0 to 1 in count bands (1 to 64), evenly spaced in pitch from 40 Hz to 16 kHz
    bands: (count: number) -> { number },
    -- from 0 to 1
    volume: () -> number,
    set_volume: (level: number) -> (),
    muted: () -> boolean,
    set_muted: (muted: boolean) -> (),
}

-- What this package keeps between runs: JSON values by key, up to 1 MB in all. Copies of the package
-- share one store. glassdeckd saves it a moment after it changes; the app's previews keep it only while
-- they run.
declare store: {
    get: (key: string) -> any,
    -- nil deletes
    set: (key: string, value: any) -> (),
}

declare media: {
    -- nil when nothing is playing or paused
    current: () -> NowPlaying?,
    -- ask the player; an error when nothing is playing. A player that refuses says so in the log
    play_pause: () -> (),
    next: () -> (),
    previous: () -> (),
}

-- A request: method defaults to GET; timeout is in seconds (10 when left out, at most 30)
export type Request = {
    method: ("GET" | "POST" | "PUT" | "PATCH" | "DELETE")?,
    url: string,
    headers: { [string]: string }?,
    body: string?,
    timeout: number?,
}

export type Response = {
    -- a 2xx status
    ok: boolean,
    -- 0 when nothing answered
    status: number,
    -- names in lower case
    headers: { [string]: string },
    -- the bytes as they came, so image.fill(response.body, ...) works for pictures
    body: string,
    -- why nothing answered: a timeout, DNS, TLS
    error: string?,
}

-- HTTP and HTTPS. HTTP isn't encrypted, so others on the network can read it. Up to 10 redirects are
-- followed; to another site, they leave out every header that could be a password or key, and never
-- resend a body: that response comes back as it is. Each call waits, so use it inside every,
-- bridge.on_<message> and script.on_options; other callbacks keep running meanwhile.
-- A live connection from net.websocket. Register with socket.on_message(fn); send with socket:send(text).
export type Socket = {
    -- each message as text (a binary one's bytes as a string), up to 4 MB
    on_message: (callback: (text: string) -> ()) -> (),
    -- once, when either side closes or the connection fails (1006, with the reason)
    on_close: (callback: (code: number, reason: string) -> ()) -> (),
    -- a text message, up to 1 MB
    send: (self: Socket, text: string) -> (),
    close: (self: Socket) -> (),
}

declare net: {
    get: (url: string) -> Response,
    request: (request: Request) -> Response,
    -- all at once; the responses in the same order
    all: (requests: { string | Request }) -> { Response },
    -- ws:// or wss://, up to 8 open at once; they close when the host half stops. Reconnecting is the script's job
    websocket: (url: string, options: { headers: { [string]: string }? }?) -> Socket,
}

declare json: {
    -- null reads as nil
    decode: (text: string) -> any,
    -- a table with keys 1 to n is an array, else an object; an empty table is {}
    encode: (value: any) -> string,
}
