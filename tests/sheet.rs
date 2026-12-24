mod common;
use common::*;
use grinder::core::clip::Clip;
use grinder::core::sheet::{View, contact_sheet};

#[test]
fn png_dimensions() {
    let r = load(Opts::default());
    let (png, _) = contact_sheet(
        &r,
        &Clip::new("a", 20, 30),
        &[0, 3, 6, 9, 12, 15, 18],
        View::Side,
    )
    .unwrap();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
    assert_eq!((pm.width(), pm.height()), (768, 256));
}

#[test]
fn too_many_frames_errors() {
    let r = load(Opts::default());
    assert!(
        contact_sheet(
            &r,
            &Clip::new("a", 20, 30),
            &(0..19).collect::<Vec<_>>(),
            View::Side
        )
        .is_err()
    );
}

#[test]
fn caption_lists_frames() {
    let r = load(Opts::default());
    let (_, cap) = contact_sheet(&r, &Clip::new("a", 20, 30), &[0, 3], View::Front).unwrap();
    assert_eq!(cap, "cells L→R, top→bottom: f0 f3");
}

#[test]
fn left_limb_is_blue_somewhere() {
    let r = load(Opts::default());
    let (png, _) = contact_sheet(&r, &Clip::new("a", 20, 30), &[0], View::Front).unwrap();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
    assert!(pm.pixels().iter().any(|p| p.red().abs_diff(0x3b) <= 10
        && p.green().abs_diff(0x82) <= 10
        && p.blue().abs_diff(0xf6) <= 10));
}
