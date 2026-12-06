script.every(1, function()
    local cpu = system.cpu()
    local gpu = system.gpu()
    local memory = system.memory()
    local vram = if gpu and gpu.memory_used and gpu.memory_total then { used = gpu.memory_used, total = gpu.memory_total } else nil
    keyboard.bridge.usage({
        cores = cpu.cores,
        cpu = { name = cpu.name, percent = cpu.percent },
        gpu = if gpu then { name = gpu.name or "GPU", percent = gpu.percent } else nil,
        memory = { used = memory.used, total = memory.total },
        vram = vram,
    })
end)
