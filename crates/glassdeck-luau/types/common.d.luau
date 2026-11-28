-- Shared by keyboard.luau and host.luau. Load this plus the file for the half you're editing.

-- A file in this package: script.resources.icons.rain for assets/<half>/icons/rain.svg, or
-- script.resource("icons/rain.svg") for a path built while running, which fails if the file isn't there.
declare extern type Resource with
    -- the file's bytes
    function read(self): string
end

