---
title: Connecting an AI
sidebar:
  order: 7
---

An AI program that speaks MCP, like Claude Code, can read your packages and key layers, look up the script API, and check its work for mistakes. It can't change anything in your library.

## Adding it

Glassdeck comes with a program called `glassdeck.exe`, in the folder Glassdeck is installed in. For Claude Code, run this once, with that folder in place of `<Glassdeck folder>`:

```text
claude mcp add --scope user glassdeck -- "<Glassdeck folder>\glassdeck.exe" mcp
```

For another program, add an MCP server that runs `glassdeck.exe` with the argument `mcp`.

Keep Glassdeck open while the AI works, because the app does the checking. If it's closed, the AI is told to ask you to open it.

## What it can do

| Tool | What the AI gets |
| --- | --- |
| `list` | Every package and key layer in your library, and why one can't be read |
| `read` | The files of one package or layer |
| `api_types` | The script types for one kind of package, or the layer format, and a small example |
| `check` | The mistakes in a package or layer, with their file and line |

`check` takes the id of something in your library, or the full path of a folder on your PC. The folder can be one package, or have several packages in it and their key layers in `layers/`. A layer can use key sets from that folder and from your library.

A layer's keys are checked against the keyboard's default keymap, so a key you've remapped yourself gives a warning.

## Where an AI should write

Have the AI write its packages in a project folder outside `AppData`. Windows can give programs started by some apps, Claude's desktop app among them, their own copy of new files in `AppData`, and Glassdeck can't see those.

Any program on your PC that you run can use these tools too. Programs on other computers can't.
