keyboard.bridge.binds({
    { key = "N", label = "Landing gear" },
    { key = "V", label = "Scan" },
})

local function follow(app: string?)
    keyboard.bridge.mode(if app == "Game" then "flight" else "menu")
end

script.on_focused_app(follow)
follow(system.focused_app())
