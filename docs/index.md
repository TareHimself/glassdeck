---
title: How it works
description: Write widgets, key effects and backgrounds for the Flux keyboard's screen.
---

There are three kinds of thing you can add to the keyboard's screen. A widget draws in a box you place on the screen, usually in the band above the function keys. A key effect draws each time you press a key. A background fills the screen behind the keys, and it can be a video, a picture, or a canvas, which is a Slang shader you write yourself. These docs call all three packages, because they're made the same way.

You make them in the Glassdeck app with New widget, New effect or New background. The app previews your changes as you type, and nothing reaches the keyboard until you press Apply to keyboard.

## The keyboard and your PC

A package can run on two machines at once. The keyboard has a small computer of its own, and all the drawing happens there. Your PC runs glassdeckd, the part of Glassdeck that talks to the keyboard over USB. The keyboard can't see things like how busy your CPU is or which song is playing, so a package can have a second script that runs on your PC and sends them over.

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

`keyboard.luau` runs on the keyboard and draws. `host.luau` runs on your PC. It can't draw, but it can read the system, control media and use the internet. The two scripts can't call each other's functions, so they send messages instead, and `bridge.luau` lists the messages. [Talking to the PC](page:guides/host) goes through an example.

## The scripts

Each script has a tab in the editor.

| Script | What it's for |
| --- | --- |
| `keyboard.luau` | Draws on the keyboard |
| `host.luau` | Runs on your PC, when the package needs it |
| `bridge.luau` | The messages `keyboard.luau` and `host.luau` send each other |
| `options.luau` | Settings people can change in the app, like a colour or a city |
| `canvas.slang` | The shader that draws a canvas background |
| `effect.slang` | The shader that draws a shader key effect |

Pictures and other files go in the editor's Resources tab, which [Resources and sprites](page:guides/resources) covers.

Each script can only use the functions that work where it runs. On every reference page, the labels next to the title show which scripts can use it.

## Types made from your own files

A few types come from your package itself, so they aren't in the reference. `Options` has a field for each option in `options.luau`. `MessagesHeard` and `MessagesSent` come from `bridge.luau`. `KeyboardResources` and `HostResources` match the files in the Resources tab. In a canvas or a shader effect, `inputs` matches the shader's `[Inputs]`. The editor updates these types as you edit, so they show up in its completions.
