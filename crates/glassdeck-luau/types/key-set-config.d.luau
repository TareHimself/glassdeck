-- A key set's `config.luau` also declares its keys.

-- What `key` says about a key besides its id and title. `prevents_default` replaces the key's own code
-- when it's true, and is false when left out.
export type KeyFlags = { prevents_default: boolean? }

-- Declares a key, at the top of `config.luau`. `body` declares the options each placed copy of the key
-- has, with `option`, `section` and `heading`; inside it, `current` is that key's values. Options outside
-- every `key` are the set's own, which `keyboard.luau` reads with `script.on_options`.
declare function key(id: string, title: string, flags: KeyFlags?, body: (() -> ())?): ()
