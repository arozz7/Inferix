//! Closes holes that background removal punched into a subject.
//!
//! The model sometimes takes a light or a dark detail inside the subject for background: the
//! spots of a mushroom, the eyes of a ghost. A real gap (inside a ring, under a mug's handle)
//! shows the same background as around the subject, so the two are told apart by colour.

use std::io::Cursor;

use anyhow::{Context, Result};
use axum::body::Bytes;
use image::{ImageFormat, RgbaImage};

/// Below this alpha a pixel counts as cut away.
const CUT_AWAY: u8 = 128;
/// How far a hole's colour must be from the background's to be part of the subject, as a
/// mean difference per channel. Real gaps measure under 10, punched holes over 40.
const NOT_BACKGROUND: u8 = 25;
/// The soft edge of a hole that is closed with it, in pixels.
const RIM: usize = 3;

/// `cut` with its punched holes closed. `source` is the picture that was cut: what was
/// transparent in it already stays as it was.
pub(super) fn close_holes(source: &[u8], cut: Bytes) -> Result<Bytes> {
    let mut picture = image::load_from_memory(&cut)
        .context("the cut-out could not be read")?
        .into_rgba8();
    let source = image::load_from_memory(source)
        .context("the picture could not be read")?
        .into_rgba8();
    if source.dimensions() != picture.dimensions() || !close(&source, &mut picture) {
        return Ok(cut);
    }
    let mut png = Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png)?;
    Ok(png.into_inner().into())
}

/// Close the holes of `picture`. True if anything changed.
fn close(source: &RgbaImage, picture: &mut RgbaImage) -> bool {
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    let cut_away: Vec<bool> = picture.pixels().map(|p| p.0[3] < CUT_AWAY).collect();
    let (outside, holes) = regions(&cut_away, width, height);
    let Some(background) = median_colour(picture, &outside) else {
        return false;
    };
    let mut changed = false;
    for hole in holes {
        if !is_punched(picture, &hole, background) {
            continue;
        }
        for index in with_rim(&hole, width, height) {
            let (x, y) = ((index % width) as u32, (index / width) as u32);
            if source.get_pixel(x, y).0[3] == u8::MAX {
                picture.get_pixel_mut(x, y).0[3] = u8::MAX;
                changed = true;
            }
        }
    }
    changed
}

/// The cut-away pixels connected to the picture's edge, and each enclosed group of them.
fn regions(cut_away: &[bool], width: usize, height: usize) -> (Vec<usize>, Vec<Vec<usize>>) {
    let mut seen = vec![false; cut_away.len()];
    let mut outside = Vec::new();
    let mut holes = Vec::new();
    for start in 0..cut_away.len() {
        if !cut_away[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut region = vec![start];
        let mut next = 0;
        let mut at_edge = false;
        while let Some(&index) = region.get(next) {
            next += 1;
            let (x, y) = (index % width, index / width);
            at_edge |= x == 0 || y == 0 || x + 1 == width || y + 1 == height;
            for neighbour in neighbours(x, y, width, height).into_iter().flatten() {
                if cut_away[neighbour] && !seen[neighbour] {
                    seen[neighbour] = true;
                    region.push(neighbour);
                }
            }
        }
        if at_edge {
            outside.append(&mut region);
        } else {
            holes.push(region);
        }
    }
    (outside, holes)
}

fn neighbours(x: usize, y: usize, width: usize, height: usize) -> [Option<usize>; 4] {
    let index = y * width + x;
    [
        (x > 0).then(|| index - 1),
        (x + 1 < width).then(|| index + 1),
        (y > 0).then(|| index - width),
        (y + 1 < height).then(|| index + width),
    ]
}

/// The median of each colour channel over `pixels`, or nothing if there are none.
fn median_colour(picture: &RgbaImage, pixels: &[usize]) -> Option<[u8; 3]> {
    if pixels.is_empty() {
        return None;
    }
    let raw = picture.as_raw();
    Some(std::array::from_fn(|channel| {
        median(pixels.iter().map(|index| raw[index * 4 + channel]))
    }))
}

fn median(values: impl Iterator<Item = u8>) -> u8 {
    let mut counts = [0usize; 256];
    let mut total = 0;
    for value in values {
        counts[usize::from(value)] += 1;
        total += 1;
    }
    let mut below = 0;
    for (value, count) in (0..=u8::MAX).zip(counts) {
        below += count;
        if below * 2 >= total {
            return value;
        }
    }
    0
}

fn is_punched(picture: &RgbaImage, hole: &[usize], background: [u8; 3]) -> bool {
    let raw = picture.as_raw();
    let distance = median(hole.iter().map(|index| {
        let sum: u16 = (0..3)
            .map(|c| u16::from(raw[index * 4 + c].abs_diff(background[c])))
            .sum();
        (sum / 3) as u8
    }));
    distance > NOT_BACKGROUND
}

/// The pixels of `hole` and those up to `RIM` steps around it.
fn with_rim(hole: &[usize], width: usize, height: usize) -> Vec<usize> {
    let mut all: std::collections::HashSet<usize> = hole.iter().copied().collect();
    let mut edge = hole.to_vec();
    for _ in 0..RIM {
        let mut grown = Vec::new();
        for index in edge {
            for neighbour in neighbours(index % width, index / width, width, height)
                .into_iter()
                .flatten()
            {
                if all.insert(neighbour) {
                    grown.push(neighbour);
                }
            }
        }
        edge = grown;
    }
    all.into_iter().collect()
}
