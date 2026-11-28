type City = { name: string, offset: number? }

-- Home first; offset is seconds from UTC, nil until Open-Meteo answers
export type cities = KeyboardState<{ list: { City } }>
