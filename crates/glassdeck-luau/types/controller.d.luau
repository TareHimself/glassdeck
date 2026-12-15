-- A controller's `keyboard.luau`. It runs on the keyboard and turns the theme's Controlled key layers on
-- and off. It hears its `host.luau` on `bridge`, and can't send it anything.

-- Every Controlled layer with one name, in both stacks.
declare extern type ControlledLayer with
    -- Whether this script turned it on.
    active: boolean
    -- Turns it on or off. Each Controlled layer starts off whenever the controller starts.
    function set_active(self, on: boolean): ()
end

-- The theme's key layers.
declare layers: {
    -- The Controlled layers by the names you gave them in the Layers tab, as in
    -- `layers.controlled.Music:set_active(true)`. A name the theme doesn't have is an error.
    controlled: { [string]: ControlledLayer },
}

-- The `script` table of a controller.
declare extern type ControllerScript extends Keyboard with
    -- The package's files for the keyboard, from the Resources tab, as tables.
    resources: KeyboardResources
end

-- This script.
declare script: ControllerScript
