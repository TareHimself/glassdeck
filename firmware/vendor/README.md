# Vendored crates

`rp2040-hal` is rp2040-hal 0.11.0 from crates.io with one fix, in `UsbBus::poll` in `src/usb.rs`.

The published poll reads the buffer status register, then clears every IN bit by writing `0x5555_5555`. An IN transfer that finishes between the read and the clear is never reported, so anything waiting on that endpoint waits forever. On the keyboard endpoint no new report goes out after that, and a key held at that moment repeats on the PC until the keyboard is unplugged. The patched poll clears only the bits it read, so a late completion is reported by the next poll.

rp-rs/rp-hal still had the published code on main in December 2026. Once a release fixes it, remove this copy and the `[patch.crates-io]` entry in `firmware/Cargo.toml`.
