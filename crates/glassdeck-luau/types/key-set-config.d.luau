-- A key set's or a layer's `config.luau` declares its actions.

-- What `action` says about an action besides its id and title. `prevents_default` replaces what the key
-- types when it's true, and is false when left out.
export type ActionFlags = { prevents_default: boolean? }

-- Declares an action, at the top of `config.luau`. `body` declares the options each key with the action
-- has, with `option`, `section` and `heading`; inside it, `current` is that key's values. Options outside
-- every `action` are the set's own, which `keyboard.luau` reads with `script.on_options`. A layer has none of its own.
declare function action(id: string, title: string, flags: ActionFlags?, body: (() -> ())?): ()
