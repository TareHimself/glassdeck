-- host.luau: runs on the host (the machine running glassdeckd) and talks to its keyboard half over bridge.

-- This script: what it does when things happen to it, and its files
declare script: {
    -- assets/host/ as tables: script.resources.codes is codes.json (see resources.d.luau); stays on the host
    resources: HostResources,
    -- Called when the package starts and whenever the user changes an option. Options and Changed
    -- come from options.luau (empty when the package has none); see options.d.luau.
    on_options: (callback: (options: Options, changed: Changed) -> ()) -> (),
    -- Called when the keyboard comes or goes: unplugged, back, or glassdeckd restarted. Not called
    -- at start; a script starts as if the keyboard were there and hears false at once if it isn't.
    on_keyboard: (callback: (connected: boolean) -> ()) -> (),
    -- calls callback each time that many seconds pass, the first time one interval from now, until the script stops; up to 64 timers
    every: (seconds: number, callback: () -> ()) -> (),
}

-- Messages from the keyboard half (bridge.luau): bridge.on_<message>(callback)
declare bridge: MessagesHeard

-- The keyboard half
declare keyboard: {
    -- its files, assets/keyboard/, as tables
    resources: KeyboardResources,
    -- keyboard.bridge.<message>(value) sends it a message
    bridge: MessagesSent,
    -- whether it's there now; sends while it's away are dropped, except each message's latest state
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
    -- takes it off the keyboard, so live.resource(name) draws nothing until the next put
    clear: (name: string) -> (),
}

-- Pictures made small for live.put, so the keyboard only reads small PNGs. w and h go up to 2048, and
-- pictures up to 4096 on each side are read
declare image: {
    -- a PNG or JPEG scaled to fit within w x h, keeping its shape, as a PNG
    fit: (bytes: string, w: number, h: number) -> string,
    -- a PNG or JPEG scaled and cropped to exactly w x h, keeping its shape, as a PNG
    fill: (bytes: string, w: number, h: number) -> string,
}

-- What media.current gives
export type NowPlaying = {
    -- the track's name, as the player gives it
    title: string,
    -- who made it
    artist: string,
    -- the album it's from
    album: string,
    -- false while it's paused
    playing: boolean,
    -- changes whenever the track does
    track: number,
    -- the cover as the player gave it (usually JPEG or PNG); image.fit makes it fit for live.put
    cover: string?,
    -- seconds into the track, when the player says
    position: number?,
    -- the track's length in seconds, when the player says
    duration: number?,
}

-- What the speakers are playing. Listening starts the first time a script asks, so the first answer is silence.
-- The PC's default speakers. On a machine without them, each call is an error that says so.
declare audio: {
    -- loudness from 0 to 1 in count bands (1 to 64), evenly spaced in pitch from 40 Hz to 16 kHz
    bands: (count: number) -> { number },
    -- from 0 to 1
    volume: () -> number,
    -- from 0 to 1; anything else is an error
    set_volume: (level: number) -> (),
    -- whether they're muted
    muted: () -> boolean,
    -- mutes or unmutes them
    set_muted: (muted: boolean) -> (),
}

-- What this package keeps between runs: JSON values by key, up to 1 MB in all. Copies of the package
-- share one store. glassdeckd saves it a moment after it changes; the app's previews keep it only while
-- they run.
declare store: {
    -- what was set under key, or nil
    get: (key: string) -> any,
    -- nil deletes
    set: (key: string, value: any) -> (),
}

-- What the PC is playing, from Windows' media controls. play_pause, next and previous ask the player:
-- each is an error when nothing is playing, and a player that refuses says so in the log
declare media: {
    -- nil when nothing is playing or paused
    current: () -> NowPlaying?,
    -- plays or pauses
    play_pause: () -> (),
    -- skips to the next track
    next: () -> (),
    -- goes back a track
    previous: () -> (),
}

-- What net.request and net.all send
export type Request = {
    -- GET by default
    method: ("GET" | "POST" | "PUT" | "PATCH" | "DELETE")?,
    -- http:// or https://
    url: string,
    -- names and values as strings
    headers: { [string]: string }?,
    -- up to 1 MB; a GET or DELETE has none
    body: string?,
    -- in seconds, 10 by default, at most 30
    timeout: number?,
}

-- What came back, up to 4 MB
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

-- A live connection from net.websocket. Register with socket.on_message(fn); send with socket:send(text).
export type Socket = {
    -- each message as text (a binary one's bytes as a string), up to 4 MB
    on_message: (callback: (text: string) -> ()) -> (),
    -- once, when either side closes or the connection fails (1006, with the reason)
    on_close: (callback: (code: number, reason: string) -> ()) -> (),
    -- a text message, up to 1 MB
    send: (self: Socket, text: string) -> (),
    -- closes the connection
    close: (self: Socket) -> (),
}

-- HTTP and HTTPS. HTTP isn't encrypted, so others on the network can read it. Up to 10 redirects are
-- followed; to another site, they leave out every header that could be a password or key, and never
-- resend a body: that response comes back as it is. Each call waits, so use it inside every,
-- bridge.on_<message> and script.on_options; other callbacks keep running meanwhile.
declare net: {
    -- a GET request to url
    get: (url: string) -> Response,
    -- sends the request and waits for the answer
    request: (request: Request) -> Response,
    -- all at once; the responses in the same order
    all: (requests: { string | Request }) -> { Response },
    -- ws:// or wss://, up to 8 open at once; they close when the host half stops. Reconnecting is the script's job
    websocket: (url: string, options: { headers: { [string]: string }? }?) -> Socket,
}

-- JSON text to Luau values and back
declare json: {
    -- null reads as nil
    decode: (text: string) -> any,
    -- a table with keys 1 to n is an array, else an object; an empty table is {}
    encode: (value: any) -> string,
}
