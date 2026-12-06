-- The options callback every `keyboard.luau` has.

-- What every `keyboard.luau`'s `script` has.
declare extern type OptionsEvent with
    -- Calls `callback` when the package starts and whenever someone changes an option. It's only called when
    -- `host.luau` is empty. Otherwise the options go to `host.luau`.
    on_options: (callback: (options: Options) -> ()) -> ()
end
