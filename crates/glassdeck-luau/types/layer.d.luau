-- A layer's `keyboard.luau`. It runs on the keyboard while the layer is on, and starts from the top each time
-- the layer is turned on. It handles the layer's own actions, as a key set's script does, and decides which
-- of the layer's sub-layers show, as in `sublayers.combat:set_active(true)`.

-- One of the layer's sub-layers, by its name in `sublayers`.
declare extern type SubLayer with
    -- Whether it's on.
    active: boolean
    -- Turns it on or off. While two sub-layers that are on have the same key, the higher one shows.
    function set_active(self, on: boolean): ()
end

-- What a script puts on a key of a dynamic sub-layer: the `id` of an action from the layer's `config.luau`,
-- and values for that action's options. Options left out have their defaults.
export type LayerKey = { id: string, options: any }

-- A dynamic sub-layer, whose keys the script gives.
declare extern type DynamicSubLayer extends SubLayer with
    -- Puts these keys in it, by the id of the key each goes on, and takes out the ones it had. Ids this
    -- keyboard has no key for, such as `Numpad8`, are left out. It works while the sub-layer is off too.
    function set_keys(self, keys: { [string]: LayerKey }): ()
end

-- The `script` table of a layer, before its actions.
declare extern type Layer extends KeySet with
    -- Calls `callback` when the layer is turned off, before the script stops. It isn't called after an error.
    on_unload: (callback: () -> ()) -> ()
end
