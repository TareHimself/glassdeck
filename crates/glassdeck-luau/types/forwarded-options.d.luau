-- script.on_options in keyboard.luau, when there's an options.luau and host.luau is blank

-- What the script tables of keyboard.luau share
declare extern type OptionsEvent with
    -- Called when the package starts and whenever the user changes an option
    on_options: (callback: (options: Options) -> ()) -> ()
end
