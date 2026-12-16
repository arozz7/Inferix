use std::io::Cursor;

use axum::body::Bytes;
use image::{ImageFormat, Rgba, RgbaImage};

use super::cutout_holes::close_holes;

const GREY: [u8; 3] = [200, 200, 200];
const RED: [u8; 3] = [200, 30, 30];

/// A red square on grey with a smaller square of `inside` in its middle, and the cut-out a
/// model would make of it that takes the middle for background.
fn case(inside: [u8; 3]) -> (Bytes, Bytes) {
    let colour = |x: u32, y: u32| {
        let within = |from: u32, to: u32| (from..to).contains(&x) && (from..to).contains(&y);
        match () {
            () if within(24, 40) => (inside, 0),
            () if within(8, 56) => (RED, 255),
            () => (GREY, 0),
        }
    };
    let source = RgbaImage::from_fn(64, 64, |x, y| {
        let ([r, g, b], _) = colour(x, y);
        Rgba([r, g, b, 255])
    });
    let cut = RgbaImage::from_fn(64, 64, |x, y| {
        let ([r, g, b], a) = colour(x, y);
        Rgba([r, g, b, a])
    });
    (png(&source), png(&cut))
}

fn png(picture: &RgbaImage) -> Bytes {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner().into()
}

fn alpha(picture: &Bytes, x: u32, y: u32) -> u8 {
    image::load_from_memory(picture)
        .unwrap()
        .into_rgba8()
        .get_pixel(x, y)
        .0[3]
}

#[test]
fn a_white_detail_inside_the_subject_is_kept() {
    let (source, cut) = case([252, 252, 252]);
    let closed = close_holes(&source, cut).unwrap();
    assert_eq!(alpha(&closed, 32, 32), 255);
}

#[test]
fn a_dark_detail_inside_the_subject_is_kept() {
    let (source, cut) = case([18, 18, 18]);
    let closed = close_holes(&source, cut).unwrap();
    assert_eq!(alpha(&closed, 32, 32), 255);
}

#[test]
fn a_gap_that_shows_the_background_stays_open() {
    let (source, cut) = case([205, 205, 207]);
    let closed = close_holes(&source, cut.clone()).unwrap();
    assert_eq!(closed, cut);
}

#[test]
fn the_background_around_the_subject_stays_cut_away() {
    let (source, cut) = case([252, 252, 252]);
    let closed = close_holes(&source, cut).unwrap();
    assert_eq!(alpha(&closed, 2, 2), 0);
}

#[test]
fn a_hole_that_was_transparent_already_stays_open() {
    let (_, cut) = case([18, 18, 18]);
    let closed = close_holes(&cut, cut.clone()).unwrap();
    assert_eq!(alpha(&closed, 32, 32), 0);
}

#[test]
fn a_cut_out_of_another_size_is_left_alone() {
    let (_, cut) = case([18, 18, 18]);
    let other = png(&RgbaImage::new(8, 8));
    assert_eq!(close_holes(&other, cut.clone()).unwrap(), cut);
}
