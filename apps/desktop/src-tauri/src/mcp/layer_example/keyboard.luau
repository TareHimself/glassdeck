bridge.on_mode(function(mode)
    sublayers.flight:set_active(mode == "flight")
end)

bridge.on_binds(function(binds)
    local keys: { [string]: LayerKey } = {}
    for _, bind in binds do
        keys[bind.key] = { id = "label", options = { text = bind.label } }
    end
    sublayers.binds:set_keys(keys)
end)

script.actions.label.on_draw(function(key, ui)
    ui:text(key.options.text, { font_size = "fill" })
end)
