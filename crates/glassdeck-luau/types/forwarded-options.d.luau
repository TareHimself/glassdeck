-- The options callback, for a `keyboard.luau` whose package has an `options.luau` and a blank `host.luau`.

-- The part of `script` with the options. It's empty when `host.luau` takes the options.
declare extern type OptionsEvent with
    -- Calls `callback` when the package starts and whenever someone changes an option. It's only called when
    -- `host.luau` is empty. Otherwise the options go to `host.luau`.
    on_options: (callback: (options: Options) -> ()) -> ()
end
