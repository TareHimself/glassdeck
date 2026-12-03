script.every(1, function()
    keyboard.bridge.usage({ cpu = system.cpu().percent, memory = system.memory().percent })
end)
