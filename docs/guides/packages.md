---
title: What a package is
sidebar:
  order: 1
---

A package is a folder of scripts and files. There are three types:

| Type | What it draws |
| --- | --- |
| widget | A box on the band above the F-row, drawn by `keyboard.luau`. |
| effect | Something on each key press, drawn by `keyboard.luau` or by a Slang shader. |
| background | A video, an image, or a canvas: a Slang shader drawn every frame, with an optional `keyboard.luau` that feeds it. |

In the app, **New widget**, **New effect** and **New background** each make one. Edits show in the app's preview, and **Apply to keyboard** sends them to the keyboard.

## Two machines, two halves

A package runs on two machines. The keyboard has its own computer, which draws. The host is your PC, where glassdeckd runs. They're connected over USB.

<svg viewBox="0 0 720 190" role="img" aria-label="host.luau runs on the host, keyboard.luau on the keyboard, and they send each other the messages bridge.luau declares, over USB" style="width:100%;max-width:720px;font-family:var(--sl-font);font-size:15px">
  <defs>
    <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M0 0L10 5L0 10z" style="fill:var(--sl-color-accent)" />
    </marker>
  </defs>
  <rect x="2" y="30" width="250" height="130" rx="14" style="fill:var(--sl-color-gray-6);stroke:var(--sl-color-gray-5)" />
  <text x="127" y="68" text-anchor="middle" style="fill:var(--sl-color-white);font-weight:600">host (your PC)</text>
  <text x="127" y="100" text-anchor="middle" style="fill:var(--sl-color-gray-2)">glassdeckd runs host.luau</text>
  <text x="127" y="126" text-anchor="middle" style="fill:var(--sl-color-gray-3)">system, media, net, store</text>
  <rect x="468" y="30" width="250" height="130" rx="14" style="fill:var(--sl-color-gray-6);stroke:var(--sl-color-gray-5)" />
  <text x="593" y="68" text-anchor="middle" style="fill:var(--sl-color-white);font-weight:600">keyboard</text>
  <text x="593" y="100" text-anchor="middle" style="fill:var(--sl-color-gray-2)">runs keyboard.luau</text>
  <text x="593" y="126" text-anchor="middle" style="fill:var(--sl-color-gray-3)">draws with ui</text>
  <line x1="262" y1="95" x2="458" y2="95" marker-start="url(#arrow)" marker-end="url(#arrow)" style="stroke:var(--sl-color-accent);stroke-width:2" />
  <text x="360" y="82" text-anchor="middle" style="fill:var(--sl-color-gray-2)">bridge.luau's messages</text>
  <text x="360" y="118" text-anchor="middle" style="fill:var(--sl-color-gray-3)">over USB</text>
</svg>

| File | What it's for |
| --- | --- |
| `manifest.json` | The package's id, title, type and size. |
| `keyboard.luau` | Runs on the keyboard and draws. |
| `host.luau` | Optional. Runs on the host, for what only the PC knows: CPU use, the song playing, the internet. |
| `bridge.luau` | Declares the messages the two halves send each other. |
| `options.luau` | Declares what the user can set in the app. |
| `assets/keyboard/`, `assets/host/` | Files each half can read: icons, sprites, data. |

Each script is checked against its own types, and [Scripts](page:reference) lists what each one gets. A keyboard script can't reach the PC, and a host script can't draw, so anything one half needs from the other goes over the bridge.

## The manifest

The clock's:

<!-- sample content/widgets/clock/manifest.json -->

- `id` is `tld.entity.name`, unique among packages of its type.
- `api` is the scripting API version the package was written for. Packages for older versions keep working.
- For a widget, `details.size` is its starting size in pixels, and `min` and `max` limit how far the user can resize it.
