//! Alone in its own test binary, so nothing else has started Media Foundation in the process.
#![cfg(windows)]

use std::path::Path;

#[test]
fn a_frame_reads_on_a_thread_that_never_started_media_foundation() {
    let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/hidden-details.mp4");
    let size = std::thread::spawn(move || glassdeck_convert::video::frame_at(&video, 0.0).map(|(w, h, _)| (w, h)).map_err(|e| format!("{e:#}")))
        .join()
        .unwrap();
    assert!(size.is_ok(), "{size:?}");
}
