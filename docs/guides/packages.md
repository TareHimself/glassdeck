---
title: What a package is
sidebar:
  order: 1
---

Everything you add to the keyboard is a package: a folder with a manifest and a few scripts. There are three kinds. A widget draws in a box on the strip above the F-row. A key effect draws around a key each time you press it. A background fills the screen behind the keys, and it can be a video, a picture or a canvas, which is a Slang shader you write yourself.

You make them in the Glassdeck app with New widget, New effect or New background. The app previews your changes as you type, and nothing reaches the keyboard until you press Apply to keyboard.

## The keyboard and your PC

A package can run on two machines at once. The keyboard has a small computer of its own, and that's where all the drawing happens. Your PC runs glassdeckd, the part of Glassdeck that talks to the keyboard over USB. Some things only the PC knows, like how busy its CPU is or which song is playing, so a package can have a second script that runs there.

<svg viewBox="0 0 720 190" role="img" aria-label="host.luau runs on your PC, keyboard.luau on the keyboard, and they send each other the messages in bridge.luau, over USB" style="width:100%;max-width:720px;font-family:var(--sl-font);font-size:15px">
  <defs>
    <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M0 0L10 5L0 10z" style="fill:var(--sl-color-accent)" />
    </marker>
  </defs>
  <rect x="2" y="30" width="250" height="130" rx="14" style="fill:#15181e;stroke:rgba(255,255,255,.1)" />
  <text x="127" y="68" text-anchor="middle" style="fill:#e9edf3;font-weight:600">Your PC</text>
  <text x="127" y="100" text-anchor="middle" style="fill:#c9d1dc">glassdeckd runs host.luau</text>
  <text x="127" y="126" text-anchor="middle" style="fill:#a1abb9">system, media, net, store</text>
  <rect x="468" y="30" width="250" height="130" rx="14" style="fill:#15181e;stroke:rgba(255,255,255,.1)" />
  <text x="593" y="68" text-anchor="middle" style="fill:#e9edf3;font-weight:600">Keyboard</text>
  <text x="593" y="100" text-anchor="middle" style="fill:#c9d1dc">runs keyboard.luau</text>
  <text x="593" y="126" text-anchor="middle" style="fill:#a1abb9">draws with ui</text>
  <line x1="262" y1="95" x2="458" y2="95" marker-start="url(#arrow)" marker-end="url(#arrow)" style="stroke:var(--sl-color-accent);stroke-width:2" />
  <text x="360" y="82" text-anchor="middle" style="fill:#c9d1dc">messages from bridge.luau</text>
  <text x="360" y="118" text-anchor="middle" style="fill:#a1abb9">over USB</text>
</svg>

So a package has up to two halves. `keyboard.luau` runs on the keyboard and draws. `host.luau` runs on your PC, where it can't draw but can read the system, control media and reach the internet. The halves can't call each other's functions, so they send messages instead, and `bridge.luau` lists the messages a package uses. [Talking to the PC](page:guides/host) walks through one.

## The files

| File | What it's for |
| --- | --- |
| `manifest.json` | The package's id, title, kind and size |
| `keyboard.luau` | Draws on the keyboard |
| `host.luau` | Runs on your PC, when the package needs it |
| `bridge.luau` | The messages the two halves send each other |
| `options.luau` | What people can change in the app, like a colour or a city |
| `assets/keyboard/`, `assets/host/` | Pictures and other files for each half |

Each script only gets what makes sense where it runs. On every reference page, the labels next to the title say which scripts have it.

## The manifest

Here's the clock's:

<!-- sample content/widgets/clock/manifest.json -->

The `id` looks like `tld.entity.name`, and no two packages of the same kind can share one. `api` is the version of the scripting API the package was written for, and Glassdeck keeps running packages written for older versions. For a widget, `details.size` is how big it starts, in pixels, and `min` and `max` stop people resizing it too far either way.

## Types made from your own files

A few types come from the package itself, so they aren't in the reference. `Options` has a field for each option in `options.luau`. `MessagesHeard` and `MessagesSent` come from `bridge.luau`. `KeyboardResources` and `HostResources` follow the files under `assets/`. In a canvas or a shader effect, `inputs` matches the shader's `[Inputs]`. The app's editor knows all of them, so they show up in its completions as you type.
