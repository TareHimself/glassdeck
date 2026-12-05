-- Types that `keyboard.luau` and `host.luau` share. Load them along with the types for the half you're
-- editing.

-- A file in this package, such as `script.resources.icons.rain` for `assets/<half>/icons/rain.svg`.
declare extern type Resource with
    -- The file's bytes, as a string.
    function read(self): string
end

-- A sprite in this package, such as `script.resources.run` for `assets/<half>/run.sprite.json` and its
-- parts. Give it to `sprite.auto` or `sprite.manual`.
declare extern type SpriteResource with
    -- The `.sprite.json` file's bytes, as a string.
    function read(self): string
end

-- What `system.cpu` gives.
export type Cpu = {
    -- The CPU's name.
    name: string,
    -- How many logical cores it has.
    cores: number,
    -- How busy the CPU has been since the last call, from 0 to 100. The first call gives 0.
    percent: number,
    -- How busy each logical core has been since the last call, from 0 to 100.
    per_core: { number },
}

-- What `system.memory` gives.
export type Memory = {
    -- Bytes in use.
    used: number,
    -- Bytes available for use.
    available: number,
    -- Bytes in all.
    total: number,
    -- How much is used, from 0 to 100.
    percent: number,
}

-- A mounted disk, as `system.disks` lists it.
export type Disk = {
    -- Where it's mounted, such as `"C:"` or `"/"`.
    name: string,
    -- Bytes in use.
    used: number,
    -- The disk's size in bytes.
    total: number,
}

-- What `system.network` gives: bytes a second, all network interfaces together, since the last call.
export type Network = {
    -- Bytes a second received.
    down: number,
    -- Bytes a second sent.
    up: number,
}

-- What `system.gpu` gives. A field the machine doesn't report is `nil`.
export type Gpu = {
    -- Such as "NVIDIA GeForce RTX 5080" or "Mali-G52".
    name: string?,
    -- Load from 0 to 100. On the PC, it's the load since the last call. On the keyboard, it's what Linux
    -- last measured.
    percent: number?,
    -- The keyboard only. Windows doesn't report it.
    clock_mhz: number?,
    -- Bytes of the GPU's own memory in use. The PC only.
    memory_used: number?,
    -- Bytes of the GPU's own memory. The PC only.
    memory_total: number?,
}

-- What `system.battery` gives.
export type Battery = {
    -- How charged it is, from 0 to 100.
    percent: number,
    -- Whether it's charging.
    charging: boolean,
    -- Minutes of charge left, or `nil` when the machine doesn't say.
    minutes_left: number?,
}

-- A temperature sensor, as `system.temperatures` lists it.
export type Temperature = {
    -- The sensor's name, as the machine gives it.
    name: string,
    -- Its temperature in °C.
    celsius: number,
}

-- What `system.info` gives.
export type MachineInfo = {
    -- The operating system's name.
    os: string,
    -- The operating system's version.
    version: string,
    -- The machine's network name.
    name: string,
}

-- The machine this script runs on: the PC in host.luau, the keyboard in keyboard.luau. Sizes are in
-- bytes (`format.bytes` writes them for people). What a machine doesn't report is `nil` or empty.
declare system: {
    -- The CPU's name, its cores, and how busy it has been since the last call.
    cpu: () -> Cpu,
    -- How much memory the machine has, and how much of it is in use.
    memory: () -> Memory,
    -- Seconds since the machine started.
    uptime: () -> number,
    -- Each mounted disk, named by where it's mounted.
    disks: () -> { Disk },
    -- Bytes a second received and sent, all network interfaces together, since the last call.
    network: () -> Network,
    -- The GPU. On the PC, it's the one with the most memory of its own. On the keyboard, it gives the
    -- GPU's name, load and clock.
    gpu: () -> Gpu?,
    -- The battery, or `nil` without one.
    battery: () -> Battery?,
    -- Each temperature sensor, in °C. Windows only reports them to administrators, so the list is empty
    -- there.
    temperatures: () -> { Temperature },
    -- The machine's operating system, its version, and the machine's network name.
    info: () -> MachineInfo,
}

-- What fills a shape: a colour or a gradient.
export type Paint = Color | Gradient
