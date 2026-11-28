type Day = { day: string, high: number, low: number }

-- days: today first
export type weather = KeyboardState<{ celsius: number, code: number, place: string, days: { Day } }>
