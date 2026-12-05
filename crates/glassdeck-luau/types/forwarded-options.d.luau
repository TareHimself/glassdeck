-- A package's `keyboard.luau` gets `script.on_options` when the package has an `options.luau` and its
-- `host.luau` is blank.

-- What the `script` tables of `keyboard.luau` share.
declare extern type OptionsEvent with
    -- Calls `callback` when the package starts and whenever the user changes an option.
    on_options: (callback: (options: Options) -> ()) -> ()
end
