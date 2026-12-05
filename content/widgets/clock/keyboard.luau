local seconds = false

script.every(1, function()
    script.redraw()
end)

-- options.luau's options, forwarded as they are (no host.luau)
script.on_options(function(options)
    seconds = options.seconds
    script.redraw()
end)

script.on_draw(function(ui: Ui)
    local time = os.date(if seconds then "%H:%M:%S" else "%H:%M")
    ui:column({ padding = ui.size.y * 0.1, gap = ui.size.y * 0.04, align = "stretch" }, function()
        ui:text(time, { font_size = "fill", align = "center", grow = 3 })
        ui:text(os.date("%A %d %B"), { font_size = "fill", align = "center", color = color.hex("#ffffffc0"), grow = 1 })
    end)
end)
