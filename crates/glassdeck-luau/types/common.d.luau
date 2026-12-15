-- Types for both `keyboard.luau` and `host.luau`.

-- A file in this package, such as `script.resources.icons.rain` for `rain.svg` in an `icons` folder.
declare extern type Resource with
    -- The file's bytes, as a string.
    function read(self): string
end

-- A sprite from the Resources tab, such as `script.resources.run` for a sprite called run. Pass it to
-- `sprite.auto` or `sprite.manual`.
declare extern type SpriteResource with
    -- The `.sprite.json` file's bytes, as a string.
    function read(self): string
end

-- What `system.cpu` returns.
export type Cpu = {
    -- The CPU's name.
    name: string,
    -- How many logical cores it has.
    cores: number,
    -- How busy the CPU has been since the last call, from 0 to 100. The first call returns 0.
    percent: number,
    -- How busy each logical core has been since the last call, from 0 to 100.
    per_core: { number },
}

-- What `system.memory` returns.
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

-- What `system.network` returns, in bytes a second since the last call, for all network interfaces together.
export type Network = {
    -- Bytes a second received.
    down: number,
    -- Bytes a second sent.
    up: number,
}

-- What `system.gpu` returns. A field the machine doesn't report is `nil`.
export type Gpu = {
    -- Such as "NVIDIA GeForce RTX 5080" or "Mali-G52".
    name: string?,
    -- Load from 0 to 100. On your PC, it's the load since the last call. On the keyboard, it's the latest
    -- reading.
    percent: number?,
    -- The GPU's clock speed. The keyboard only, because Windows doesn't report it.
    clock_mhz: number?,
    -- Bytes of the GPU's own memory in use. Your PC only.
    memory_used: number?,
    -- Bytes of the GPU's own memory. Your PC only.
    memory_total: number?,
}

-- What `system.battery` returns.
export type Battery = {
    -- How charged it is, from 0 to 100.
    percent: number,
    -- Whether it's charging.
    charging: boolean,
    -- Minutes of charge left, or `nil` when the machine doesn't report it.
    minutes_left: number?,
}

-- A temperature sensor, as `system.temperatures` lists it.
export type Temperature = {
    -- The sensor's name, as the machine reports it.
    name: string,
    -- Its temperature in °C.
    celsius: number,
}

-- What `system.info` returns.
export type MachineInfo = {
    -- The operating system's name.
    os: string,
    -- The operating system's version.
    version: string,
    -- The machine's network name.
    name: string,
}

-- The machine this script runs on, which is your PC in `host.luau` and the keyboard in `keyboard.luau`. Sizes
-- are in bytes, and `format.bytes` writes them in KB, MB or GB. What a machine doesn't report is `nil` or
-- empty.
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
    -- The GPU. On your PC, it's the one with the most memory of its own. On the keyboard, only its name, load
    -- and clock are reported.
    gpu: () -> Gpu?,
    -- The battery, or `nil` without one.
    battery: () -> Battery?,
    -- Each temperature sensor, in °C. Windows only reports them to administrators, so the list is empty
    -- there.
    temperatures: () -> { Temperature },
    -- The machine's operating system, its version, and the machine's network name.
    info: () -> MachineInfo,
    -- The app in front on your PC, by its program's name without `.exe`, such as `"Spotify"`, or `nil` when
    -- nothing is in front. Only `host.luau` can call it: the keyboard has no apps in front.
    focused_app: () -> string?,
}
