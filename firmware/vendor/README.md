# Vendored crates

`rp2040-hal` is rp2040-hal 0.11.0 from crates.io, unchanged except for one line in `src/usb.rs`, in `UsbBus::poll`.

The published poll reads the buffer status register and then clears every IN bit with `0x5555_5555`. An IN transfer that finishes between that read and the clear is never reported, so whatever waits for it waits forever. For the keyboard endpoint that leaves the last report standing, and a key held at that moment repeats on the PC until the keyboard is unplugged. The patched poll clears only the bits it read, so a late one is reported by the next poll.

rp-rs/rp-hal still had the published code on main in December 2026. Remove this copy and the `[patch.crates-io]` entry once a release fixes it.
