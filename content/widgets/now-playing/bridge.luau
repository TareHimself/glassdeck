type Track = { title: string, artist: string, playing: boolean, position: number?, duration: number? }

-- Nothing playing when `track` is nil
export type nowPlaying = KeyboardState<{ track: Track? }>

-- Whether the bars move every screen refresh (60 times a second) or with each band update (30)
export type animation = KeyboardState<{ smooth: boolean }>

-- What the speakers play, only while the track is playing
export type bands = KeyboardState<{ levels: { number } }>
