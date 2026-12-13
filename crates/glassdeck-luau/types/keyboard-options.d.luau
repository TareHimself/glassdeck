-- The options callback, for a `keyboard.luau` whose package has an `options.luau`.

-- The part of `script` with the options. It's empty when the package has no `options.luau`.
declare extern type OptionsEvent with
    -- Calls `callback` when the package starts and whenever someone changes an option. `changed` says which
    -- ones changed, and at the start they all have. Secrets never come here: only `host.luau` can read them.
    on_options: (callback: (options: Current, changed: CurrentChanged) -> ()) -> ()
end
