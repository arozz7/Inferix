//! Selecting things in a picture: what a request must look like, what is asked of the SAM 3
//! worker, and what is made of the masks it answers with. The route and the worker process do
//! the I/O; everything here is a pure function.

use std::io::Cursor;

use anyhow::{anyhow, Context, Result};
use axum::body::Bytes;
use base64::Engine;
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgba, RgbaImage};
use serde_json::{json, Value};

/// The most pixels a mask may be grown by.
pub(crate) const MAX_GROW: u32 = 64;
/// How far a mask is grown for an edit when the request does not say.
const EDIT_GROW: u32 = 8;
/// The most points in one request.
const MAX_POINTS: usize = 16;
/// The largest side of a picture, in pixels.
const MAX_SIDE: usize = 8192;
/// The longest name.
const MAX_NAME: usize = 200;
/// A click or a box has three candidates, from the part to the whole.
const MAX_CANDIDATE: usize = 2;

const FIELDS: [&str; 8] = [
    "image",
    "name",
    "box",
    "point",
    "mode",
    "output",
    "grow",
    "candidate",
];

/// What to select.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Prompt {
    /// Every instance of a name.
    Name(String),
    /// The object in a box, `[x0, y0, x1, y1]` in pixels.
    Box([f64; 4]),
    /// The object at some clicks.
    Points(Vec<Point>),
    /// The main subject of the picture, found without a prompt (BiRefNet, not SAM 3).
    Subject,
    /// Everything but the main subject.
    Background,
}

impl Prompt {
    /// Whether this is answered by the background-removal model and not by SAM 3.
    pub(crate) fn is_whole_picture(&self) -> bool {
        matches!(self, Self::Subject | Self::Background)
    }
}

/// One click, in pixels from the top left of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
    /// `true` for a click on the object, `false` for one off it.
    pub positive: bool,
}

/// What comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Output {
    /// A PNG for `/v1/images/edits`: transparent where the object is.
    EditMask,
    /// A grey PNG: white where the object is.
    Matte,
    /// Every candidate, with its score and box, as JSON.
    Json,
}

/// A request that has been checked.
#[derive(Debug)]
pub(crate) struct SegmentRequest {
    pub picture: Bytes,
    pub width: u32,
    pub height: u32,
    pub prompt: Prompt,
    pub output: Output,
    /// How far to grow the mask, in pixels.
    pub grow: u32,
    /// Which candidate to use; `None` is the best, or all instances of a name.
    pub candidate: Option<usize>,
}

/// Check the parts of a multipart request. The error is for the client.
pub(crate) fn parse_request(parts: Vec<(String, Bytes)>) -> Result<SegmentRequest, String> {
    let mut picture = None;
    let mut fields: Vec<(String, String)> = Vec::new();
    for (name, content) in parts {
        if !FIELDS.contains(&name.as_str()) {
            return Err(format!(
                "unknown field `{name}`; the fields are: {}",
                FIELDS.join(", ")
            ));
        }
        if name == "image" {
            if picture.replace(content).is_some() {
                return Err("`image` was sent twice".into());
            }
            continue;
        }
        let text =
            String::from_utf8(content.to_vec()).map_err(|_| format!("`{name}` is not text"))?;
        if name != "point" && fields.iter().any(|(known, _)| *known == name) {
            return Err(format!("`{name}` was sent twice"));
        }
        fields.push((name, text));
    }
    let picture = picture.ok_or("`image` is required: send the picture as a file")?;
    let size =
        imagesize::blob_size(&picture).map_err(|_| "`image` could not be read as a picture")?;
    if size.width > MAX_SIDE || size.height > MAX_SIDE {
        return Err(format!(
            "`image` may be at most {MAX_SIDE} pixels on a side"
        ));
    }
    let (width, height) = (size.width as u32, size.height as u32);

    let get = |name: &str| {
        fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    };
    let points: Vec<&str> = fields
        .iter()
        .filter(|(n, _)| n == "point")
        .map(|(_, v)| v.as_str())
        .collect();
    let kinds = usize::from(get("name").is_some())
        + usize::from(get("box").is_some())
        + usize::from(!points.is_empty())
        + usize::from(get("mode").is_some());
    let prompt = match kinds {
        0 => {
            return Err("send one of `name`, `box`, `point` or `mode` to say what to select".into())
        }
        1 => {
            if let Some(mode) = get("mode") {
                match mode.trim() {
                    "subject" => Prompt::Subject,
                    "background" => Prompt::Background,
                    _ => return Err("`mode` must be subject or background".into()),
                }
            } else if let Some(name) = get("name") {
                Prompt::Name(read_name(name)?)
            } else if let Some(text) = get("box") {
                Prompt::Box(read_box(text, width, height)?)
            } else {
                Prompt::Points(read_points(&points, width, height)?)
            }
        }
        _ => return Err("send only one of `name`, `box`, `point` or `mode`".into()),
    };

    let output = match get("output") {
        None | Some("edit-mask") => Output::EditMask,
        Some("matte") => Output::Matte,
        Some("json") => Output::Json,
        Some(_) => return Err("`output` must be edit-mask, matte or json".into()),
    };
    let grow = match get("grow") {
        None if output == Output::EditMask => EDIT_GROW,
        None => 0,
        Some(text) => text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|grow| *grow <= MAX_GROW)
            .ok_or(format!(
                "`grow` must be a whole number of pixels from 0 to {MAX_GROW}"
            ))?,
    };
    let candidate = match get("candidate") {
        None => None,
        Some(text) => Some(
            text.trim()
                .parse::<usize>()
                .ok()
                .filter(|index| *index <= MAX_CANDIDATE)
                .ok_or(format!("`candidate` must be from 0 to {MAX_CANDIDATE}"))?,
        ),
    };
    if prompt.is_whole_picture() && candidate.is_some() {
        return Err("`candidate` is for a `box` or `point`; a `mode` has only one answer".into());
    }
    Ok(SegmentRequest {
        picture,
        width,
        height,
        prompt,
        output,
        grow,
        candidate,
    })
}

fn read_name(text: &str) -> Result<String, String> {
    let name = text.trim();
    if name.is_empty() || name.len() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(format!(
            "`name` must be a few words, from 1 to {MAX_NAME} characters"
        ));
    }
    Ok(name.to_string())
}

fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split(',')
        .map(|part| part.trim().parse::<f64>().ok().filter(|n| n.is_finite()))
        .collect()
}

fn read_box(text: &str, width: u32, height: u32) -> Result<[f64; 4], String> {
    let bad = || {
        format!(
            "`box` must be x0,y0,x1,y1 in pixels, with x0 less than x1 and y0 less than y1, inside \
             the {width}x{height} picture"
        )
    };
    let [x0, y0, x1, y1]: [f64; 4] = numbers(text)
        .and_then(|n| n.try_into().ok())
        .ok_or_else(bad)?;
    let inside = x0 >= 0.0 && y0 >= 0.0 && x1 <= f64::from(width) && y1 <= f64::from(height);
    if inside && x0 < x1 && y0 < y1 {
        Ok([x0, y0, x1, y1])
    } else {
        Err(bad())
    }
}

fn read_points(texts: &[&str], width: u32, height: u32) -> Result<Vec<Point>, String> {
    if texts.len() > MAX_POINTS {
        return Err(format!("send at most {MAX_POINTS} `point`s"));
    }
    let bad = |text: &str| {
        format!(
            "`point` {text:?} must be x,y or x,y,0 (a click off the object) inside the \
             {width}x{height} picture"
        )
    };
    let mut points = Vec::new();
    for text in texts {
        let numbers = numbers(text).ok_or_else(|| bad(text))?;
        let (x, y, label) = match numbers[..] {
            [x, y] => (x, y, 1.0),
            [x, y, label] => (x, y, label),
            _ => return Err(bad(text)),
        };
        let inside =
            (0.0..=f64::from(width)).contains(&x) && (0.0..=f64::from(height)).contains(&y);
        if !inside || (label != 0.0 && label != 1.0) {
            return Err(bad(text));
        }
        points.push(Point {
            x,
            y,
            positive: label == 1.0,
        });
    }
    if !points.iter().any(|p| p.positive) {
        return Err("`point` needs at least one click on the object (a label of 1 or none)".into());
    }
    Ok(points)
}

/// What the worker is asked. Its model is already loaded; this is one picture and one prompt.
pub(crate) fn worker_body(request: &SegmentRequest, max_instances: u32, threshold: f64) -> Value {
    let prompt = match &request.prompt {
        Prompt::Name(name) => json!({"name": name}),
        Prompt::Box(b) => json!({"box": b}),
        Prompt::Points(points) => {
            let list: Vec<Value> = points
                .iter()
                .map(|p| json!([p.x, p.y, i32::from(p.positive)]))
                .collect();
            json!({"points": list})
        }
        // These are answered without the worker and never sent to it.
        Prompt::Subject | Prompt::Background => json!({}),
    };
    json!({
        "image": base64::engine::general_purpose::STANDARD.encode(&request.picture),
        "prompt": prompt,
        "max_instances": max_instances,
        "threshold": threshold,
    })
}

/// One thing the worker found, or one candidate for a click or a box.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    pub score: f64,
    /// `[x0, y0, x1, y1]`, inclusive, of the pixels in the mask.
    pub bbox: [u32; 4],
    /// 255 where the object is.
    pub mask: GrayImage,
}

/// The masks in the worker's answer, best first. Each must be the size of the picture.
pub(crate) fn read_answer(answer: &Value, width: u32, height: u32) -> Result<Vec<Found>> {
    let masks = answer["masks"]
        .as_array()
        .ok_or_else(|| anyhow!("the segmentation worker's answer has no masks"))?;
    let mut found = Vec::new();
    for item in masks {
        let score = item["score"].as_f64().unwrap_or(0.0);
        let png = item["png"]
            .as_str()
            .ok_or_else(|| anyhow!("a mask in the worker's answer has no picture"))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(png)
            .context("a mask in the worker's answer is not valid base64")?;
        let mask = image::load_from_memory(&bytes)
            .context("a mask in the worker's answer is not a picture")?
            .to_luma8();
        if mask.dimensions() != (width, height) {
            return Err(anyhow!(
                "a mask has the wrong size: {}x{}, not {width}x{height}",
                mask.width(),
                mask.height()
            ));
        }
        let bbox = bbox_of(&mask).unwrap_or([0, 0, 0, 0]);
        found.push(Found { score, bbox, mask });
    }
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(found)
}

/// The mask to use: all instances of a name, or the best candidate of a click or a box,
/// unless `candidate` names one. The error is for the client.
pub(crate) fn choose(
    found: &[Found],
    prompt: &Prompt,
    candidate: Option<usize>,
) -> Result<GrayImage, String> {
    if found.is_empty() {
        return Err(match prompt {
            Prompt::Name(name) => format!("no `{name}` was found in the picture"),
            Prompt::Subject => "no subject was found in the picture".into(),
            Prompt::Background => "the subject fills the picture: there is no background".into(),
            _ => "nothing was selected there".into(),
        });
    }
    match (candidate, prompt) {
        (Some(index), _) => found.get(index).map(|f| f.mask.clone()).ok_or_else(|| {
            format!(
                "`candidate` {index} is not there: only {} found",
                found.len()
            )
        }),
        (None, Prompt::Name(_)) => {
            let masks: Vec<GrayImage> = found.iter().map(|f| f.mask.clone()).collect();
            Ok(union(&masks))
        }
        (None, _) => Ok(found[0].mask.clone()),
    }
}

/// The subject (or the background) in the answer of the background-removal model: a PNG whose
/// transparency says where the subject is. Empty when there is none.
pub(crate) fn subject_found(
    cut: &[u8],
    prompt: &Prompt,
    width: u32,
    height: u32,
) -> Result<Vec<Found>> {
    let cut = image::load_from_memory(cut)
        .context("the cut-out is not a picture")?
        .to_rgba8();
    if cut.dimensions() != (width, height) {
        return Err(anyhow!(
            "the cut-out has the wrong size: {}x{}, not {width}x{height}",
            cut.width(),
            cut.height()
        ));
    }
    let want_subject = *prompt == Prompt::Subject;
    let mask = GrayImage::from_fn(width, height, |x, y| {
        let is_subject = cut.get_pixel(x, y)[3] > 127;
        Luma([if is_subject == want_subject { 255 } else { 0 }])
    });
    Ok(bbox_of(&mask)
        .map(|bbox| Found {
            score: 1.0,
            bbox,
            mask,
        })
        .into_iter()
        .collect())
}

/// The pixels set in any of `masks`, which are all one size.
pub(crate) fn union(masks: &[GrayImage]) -> GrayImage {
    let mut out = masks[0].clone();
    for mask in &masks[1..] {
        for (pixel, other) in out.pixels_mut().zip(mask.pixels()) {
            pixel[0] = pixel[0].max(other[0]);
        }
    }
    out
}

/// `[x0, y0, x1, y1]`, inclusive, of the set pixels, or `None` for an empty mask.
pub(crate) fn bbox_of(mask: &GrayImage) -> Option<[u32; 4]> {
    let mut bbox: Option<[u32; 4]> = None;
    for (x, y, pixel) in mask.enumerate_pixels() {
        if pixel[0] > 127 {
            bbox = Some(match bbox {
                None => [x, y, x, y],
                Some([x0, y0, x1, y1]) => [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
            });
        }
    }
    bbox
}

/// `mask` with every pixel within `radius` pixels of the object set too (a disc, so that the
/// room around the object is the same in every direction).
pub(crate) fn grow(mask: &GrayImage, radius: u32) -> GrayImage {
    let (width, height) = mask.dimensions();
    if radius == 0 {
        return threshold(mask);
    }
    let limit = f64::from(radius) * f64::from(radius);
    let distance = squared_distances(mask);
    let mut out = GrayImage::new(width, height);
    for (index, pixel) in out.pixels_mut().enumerate() {
        pixel[0] = if distance[index] <= limit { 255 } else { 0 };
    }
    out
}

fn threshold(mask: &GrayImage) -> GrayImage {
    let mut out = mask.clone();
    out.pixels_mut()
        .for_each(|pixel| pixel[0] = if pixel[0] > 127 { 255 } else { 0 });
    out
}

/// Each pixel's squared distance to the nearest set pixel (Felzenszwalb and Huttenlocher's
/// linear-time transform, which is exact).
fn squared_distances(mask: &GrayImage) -> Vec<f64> {
    const FAR: f64 = 1e20;
    let (width, height) = (mask.width() as usize, mask.height() as usize);
    let mut grid: Vec<f64> = mask
        .pixels()
        .map(|pixel| if pixel[0] > 127 { 0.0 } else { FAR })
        .collect();
    for x in 0..width {
        let column: Vec<f64> = (0..height).map(|y| grid[y * width + x]).collect();
        for (y, value) in transform(&column).into_iter().enumerate() {
            grid[y * width + x] = value;
        }
    }
    for y in 0..height {
        let row = transform(&grid[y * width..(y + 1) * width]);
        grid[y * width..(y + 1) * width].copy_from_slice(&row);
    }
    grid
}

/// One line of the transform.
fn transform(line: &[f64]) -> Vec<f64> {
    let n = line.len();
    let mut out = vec![0.0; n];
    let mut site = vec![0usize; n];
    let mut border = vec![0.0; n + 1];
    let mut k = 0;
    border[0] = f64::NEG_INFINITY;
    border[1] = f64::INFINITY;
    for q in 1..n {
        let s = loop {
            let p = site[k];
            let s = ((line[q] + (q * q) as f64) - (line[p] + (p * p) as f64))
                / (2.0 * (q as f64 - p as f64));
            if s <= border[k] {
                k -= 1;
            } else {
                break s;
            }
        };
        k += 1;
        site[k] = q;
        border[k] = s;
        border[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, value) in out.iter_mut().enumerate() {
        while border[k + 1] < q as f64 {
            k += 1;
        }
        let p = site[k];
        *value = (q as f64 - p as f64).powi(2) + line[p];
    }
    out
}

/// A PNG for `/v1/images/edits`: opaque white everywhere but where the object is, which is
/// transparent, as in the OpenAI mask format.
pub(crate) fn edit_mask_png(mask: &GrayImage) -> Result<Bytes> {
    let mut out = RgbaImage::new(mask.width(), mask.height());
    for (target, source) in out.pixels_mut().zip(mask.pixels()) {
        *target = Rgba([255, 255, 255, if source[0] > 127 { 0 } else { 255 }]);
    }
    png(DynamicImage::ImageRgba8(out))
}

/// A grey PNG: white where the object is, black elsewhere.
pub(crate) fn matte_png(mask: &GrayImage) -> Result<Bytes> {
    let mut matte = mask.clone();
    for pixel in matte.pixels_mut() {
        *pixel = Luma([if pixel[0] > 127 { 255 } else { 0 }]);
    }
    png(DynamicImage::ImageLuma8(matte))
}

fn png(picture: DynamicImage) -> Result<Bytes> {
    let mut out = Cursor::new(Vec::new());
    picture
        .write_to(&mut out, ImageFormat::Png)
        .context("a mask could not be written as a PNG")?;
    Ok(out.into_inner().into())
}
