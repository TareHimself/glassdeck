-- sunrises and sunsets: Unix times, from yesterday to tomorrow; cloud: 0 to 1; code: the WMO weather code
export type sky = KeyboardState<{ sunrises: { number }, sunsets: { number }, cloud: number, code: number }>
