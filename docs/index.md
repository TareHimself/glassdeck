---
title: How it works
description: Write widgets, key effects and backgrounds for the Flux keyboard's screen.
---

You can add three kinds of thing to the keyboard's screen. A widget draws in a box you place on the screen, usually in the band above the function keys. A key effect draws each time you press a key. A background fills the screen behind the keys. It can be a video, a picture, or a canvas, which is a Slang shader you write yourself.

Widgets, key effects and canvases are made of the scripts below, and these docs call each one a package. You make them in the Glassdeck app with New widget, New effect or New background. The app previews your changes as you type, and nothing reaches the keyboard until you press Apply to keyboard.

## The keyboard and your PC

All the drawing happens on the keyboard, which has a small computer of its own. A script on the keyboard can't read anything from your PC, like how busy the CPU is or which song is playing. For that, a package can have a second script, `host.luau`, that runs on your PC and sends what it reads to the keyboard over USB.

<svg viewBox="0 0 720 190" role="img" aria-label="host.luau runs on your PC, keyboard.luau on the keyboard, and they send each other the messages listed in bridge.luau, over USB" style="width:100%;max-width:720px;font-family:var(--sl-font);font-size:15px">
  <defs>
    <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M0 0L10 5L0 10z" style="fill:var(--sl-color-accent)" />
    </marker>
  </defs>
  <rect x="2" y="30" width="250" height="130" rx="14" style="fill:#15181e;stroke:rgba(255,255,255,.1)" />
  <text x="127" y="68" text-anchor="middle" style="fill:#e9edf3;font-weight:600">Your PC</text>
  <text x="127" y="100" text-anchor="middle" style="fill:#c9d1dc">runs host.luau</text>
  <text x="127" y="126" text-anchor="middle" style="fill:#a1abb9">system, media, net, store</text>
  <rect x="468" y="30" width="250" height="130" rx="14" style="fill:#15181e;stroke:rgba(255,255,255,.1)" />
  <text x="593" y="68" text-anchor="middle" style="fill:#e9edf3;font-weight:600">Keyboard</text>
  <text x="593" y="100" text-anchor="middle" style="fill:#c9d1dc">runs keyboard.luau</text>
  <text x="593" y="126" text-anchor="middle" style="fill:#a1abb9">draws with ui</text>
  <line x1="262" y1="95" x2="458" y2="95" marker-start="url(#arrow)" marker-end="url(#arrow)" style="stroke:var(--sl-color-accent);stroke-width:2" />
  <text x="360" y="82" text-anchor="middle" style="fill:#c9d1dc">messages in bridge.luau</text>
  <text x="360" y="118" text-anchor="middle" style="fill:#a1abb9">over USB</text>
</svg>

`host.luau` can't draw, but it can read the system, control media and use the internet. The two scripts can't call each other's functions, so they send each other messages, and `bridge.luau` lists the messages. [Talking to the PC](page:guides/host) goes through an example.

Your PC can also draw a canvas that's too heavy for the keyboard. Pick This device under Runs on in the Overview's Background card. `keyboard.luau` still runs on the keyboard, and if your PC stops sending pictures, the keyboard shows the built-in gradient until they come back.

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
