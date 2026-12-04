# glassdeck-cef

Renders a web page offscreen with CEF (Chromium) and encodes it like any other glassdeck-capture source. **Nothing uses it:** web backgrounds were removed, and this glue is kept apart so a web source can come back later, for example as a stream program like glassdeck-wallpaper-engine-stream. CI leaves it out (`--exclude glassdeck-cef`).

## API

| Item | Role |
|---|---|
| `WebSource::new(url, settings, duration)` | A paced `FrameSource`: CEF paints into shared D3D11 textures, copied and handed to glassdeck-capture's `GpuEncoder` |
| `WebSource::with_init_script(script)` | Runs `script` before the page's own scripts |
| `WebSource::with_background(deck)` | Serves `background://wallpaper/<entry>` from a `.deck`'s entries while the page runs; `background_url(entry)` makes such a URL |
| `wallpaper_engine_init_script(properties)` | Stands in for Wallpaper Engine's JS hooks: user properties get their defaults, audio and media stay silent |
| `helper_process_exit_code()` | Call first in `main`. Chromium relaunches the program for its renderer and GPU processes |

## Platform

- Windows only: Direct3D 11 and CEF.
- The build script builds CEF with silo through `uv`, using the silo that `native/pyproject.toml` pins (or a silo checkout named by `SILO`, to work on silo itself), and copies the CEF runtime into `target/<profile>/`.
- A program that links it should add `/DELAYLOAD:libcef.dll` in its build script, so it only loads `libcef.dll` when it renders a page.
