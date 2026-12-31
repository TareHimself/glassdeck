---
title: Connecting an AI
sidebar:
  order: 8
---

An AI program that speaks MCP, like Claude Code, can make packages and key layers for you, check them for mistakes, see what they look like, and put them in your library. Nothing reaches your keyboard until you press Apply to keyboard in Glassdeck.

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
| `api_types` | The script types for one kind of package, and a small example |
| `check` | The mistakes in a package or layer, with their file and line |
| `keyboard` | What you last applied, as text: the background, key effect, widgets and key layers, with the options you chose |
| `picture` | What a widget, background, key effect, key set or layer looks like, with what its scripts printed |
| `keyboard_picture` | The whole key area with several packages and key layers together |
| `run` | What a package's scripts printed, and the error that stopped one |
| `test_controller` | Which key layers a controller turns on, or which sub-layers a layer does, and when |
| `script_log` | What the scripts you applied printed, on your PC and on the keyboard, and the errors that stopped them |
| `make` | A new package in its project folder, the same one the app's New button starts you with |
| `copy` | A copy of packages from your library in its project folder, pictures and all |
| `import` | Everything in its project folder put into your library, or the reason it wasn't |
| `ask_to_apply` | Your answer to a question in Glassdeck: whether to put its setup on your keyboard |

`make`, `copy` and `import` write files, `ask_to_apply` asks you to change the keyboard, and the rest only read. The first two add files to the project folder and never write over one that's there. `import` is the only one that changes your library, and most AI programs ask you before they use it. The same goes for `ask_to_apply`.

`check` takes the id of something in your library, or the full path of a folder on your PC. The folder can be one package, or have several packages in it. A layer can use key sets from that folder and from your library.

A layer names each key by its id, such as `F7` or `PageUp`. `api_types` lists them all. A key that only one kind of keyboard has, such as Insert on ANSI, gives a warning.

## What's on your keyboard

`keyboard` tells the AI what you last applied, without a picture. It has the background, the key effect and each widget with its place, the options you chose for them, and your key layers with the topmost first. Secrets are never in it. For what a layer puts on each key, the AI reads that layer with `read`. If you changed or deleted something since you applied it, the AI is told.

## Seeing what it made

`picture` runs a package for a moment, with no window, and gives the AI a picture of it. That also works for a package in its project folder, before it's imported. The AI can choose the option values, a widget's size, which keys are held and for how long it runs, up to 10 seconds. A layer is drawn alone on the whole key area, and the AI can send its script messages first, such as "the game is in combat". A picture takes a few seconds to draw, and your AI program counts it as part of your usage.

The scripts run for real, so a weather widget shows the real weather. A script the AI just wrote can reach the internet too, and some AI programs ask you first. Scripts in a picture never get your secrets, nothing is playing, and they can't press keys on your PC or change its volume.

`keyboard_picture` shows the whole key area: the background, the key effect, the widgets and the keys, with the scripts of your layers running. It starts from the setup you last applied, and the AI can put other packages in its place, in the picture only. Packages in the AI's project folder are used before the ones in your library. The AI can also hold Fn or Shift, turn on Controlled layers, or look closely at one part. If a live stream is your background, the picture shows the background under it. If you changed something in your library since you applied it, the picture shows it as it is now, and the AI is told.

Without glassdeckd running, Glassdeck doesn't know what you last applied. The AI is told so, and can start a picture from an empty keyboard instead.

If a script stops with an error, the picture shows what the keyboard would show, and the AI gets the error with it.

## Finding out what a script does

`run` runs a package for a moment and gives the AI what its scripts printed. When a script stops, the AI gets the error with its file and line. It works for a widget, key effect, canvas, key set or layer, in your library or in the AI's project folder, with the option values and keys the AI chooses. It runs for a second unless the AI says otherwise, up to 10.

`test_controller` runs a controller without touching your keyboard. The AI gives it messages, such as "Spotify came to the front", and is told which Controlled layers are on after each one, and when a timer changes them. It uses the layers you last applied, or names the AI gives. The AI can also run the controller's real `host.luau`, which sees the app that is in front on your PC.

It tests a [layer with a script](page:guides/layers) the same way. The AI sends the messages that the layer's `host.luau` would send, and is told which sub-layers are on after each one and what the script put in the dynamic ones. So it can test a layer for a game without the game. If a mistake would turn the layer off on your keyboard, the AI gets the error.

In both, the internet is off unless the AI asks for it, and a request fails and says so. Scripts never get your secrets, and nothing is playing.

`script_log` is for what you already applied. It gives the AI the last 200 lines that those scripts printed or stopped with, from your PC and from the keyboard, each with its time and package. A line from the keyboard can take a second to arrive. If a script prints a secret, the AI sees `***` in its place. The AI only gets lines from since glassdeckd started. When you apply a new version of a package or take it off, its older lines go. If a background or key effect without a script fails on the keyboard, the reason is there too.

## Putting it on your keyboard

With `ask_to_apply`, the AI asks you to apply what it made. Glassdeck comes to the front with a list of what would change: layers, widgets and other parts that are added, moved or removed, and those that have a new version.

- **Apply to keyboard** applies it, like the button in the Overview.
- **Show in Overview** puts it in the Overview without applying it, so you can look at it and change it first.
- **Not now** changes nothing. So does closing the window or pressing Escape.

A new background runs where yours runs now, on this device or on the keyboard, unless you want the AI to change that. The list says when it moves. Pictures and videos always go on the keyboard.

The AI is told which one you chose. If no keyboard is connected, it's told that the setup is saved and goes on the keyboard once that connects. If you take longer than 50 seconds, it's told that you haven't answered yet. The question stays open, and your answer still counts.

What the AI didn't ask to change stays as you last applied it. If you have changes in the Overview that you haven't applied, they stay there and aren't applied either. If the AI changes the same part, that part becomes the AI's.

The AI can only ask for what is in your library. Glassdeck refuses what the Overview couldn't apply, such as widgets that overlap, without asking you.

## Your changes are safe

An AI works on its own copies in a project folder, and Glassdeck remembers what that folder last had from your library. So `import` can tell when something in your library isn't what the AI thinks it is, and it puts in everything or nothing:

- If `check` finds a mistake in any of the packages, none of them go in.
- If you changed something the AI wants to replace, the import stops and the AI gets to see your changes. It can add them to its own files, or import over them once it has seen them. If you change it again before that, the import stops again.
- If you deleted something, the import stops and tells the AI so. It has to say that it wants it back.
- If the AI brings something with the same id as one of yours that it never copied, the import stops and shows it how the two differ.

What an import replaces goes to the Recycle Bin. To get one back, drag it from the Recycle Bin into `%APPDATA%\Glassdeck\library`. Delete the new one in Glassdeck first.

If you have a package open in an editor, the editor shows the imported files right away. If you have unsaved edits there, they stay on screen, and saving asks which version to keep.

## Where an AI should write

Have the AI work in a project folder outside `AppData`, such as `C:\projects\my-keys`. Glassdeck refuses its own folders there. Windows can give programs started by some apps, Claude's desktop app among them, their own copy of new files in `AppData`, and Glassdeck can't see those.

The project folder can also be a Git repository. Glassdeck doesn't look for packages in folders whose names start with a dot, and it never copies or imports a package's own `.git` folder. If a package in your library has a `.git` folder, an import that would replace that package stops.

Any program on your PC that you run can use these tools too. Programs on other computers can't.
