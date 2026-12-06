type Chip = { name: string, percent: number? }
type Amount = { used: number, total: number }

-- gpu and vram are nil when the PC doesn't report them
export type usage = KeyboardState<{ cores: number, cpu: Chip, gpu: Chip?, memory: Amount, vram: Amount? }>
