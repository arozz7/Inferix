//! The last step of a music track: its bit depth and its peak level.
//!
//! The renderer's tracks peak at full scale (0 dBFS), which leaves a mastering chain or an
//! ogg encoder no room. A client can ask for a lower peak and for 24-bit or 32-bit float WAV.
//! Without either the track is returned as it came.

/// How the samples of a WAV file are stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Depth {
    /// 16-bit integers.
    #[default]
    Bits16,
    /// 24-bit integers.
    Bits24,
    /// 32-bit floating point.
    Float32,
}

impl Depth {
    /// The depth a client names in `bit_depth`.
    pub(crate) fn from_bits(bits: u64) -> Option<Self> {
        match bits {
            16 => Some(Self::Bits16),
            24 => Some(Self::Bits24),
            32 => Some(Self::Float32),
            _ => None,
        }
    }

    /// The number a client names it by.
    pub(crate) fn bits(self) -> u16 {
        match self {
            Self::Bits16 => 16,
            Self::Bits24 => 24,
            Self::Float32 => 32,
        }
    }
}

/// How a finished track is to be delivered.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Finish {
    pub depth: Depth,
    /// The highest sample may be no louder than this many dB below full scale (0 or less).
    pub peak_dbfs: Option<f64>,
}

impl Finish {
    /// Does the track need any work, or is it returned as the renderer wrote it?
    pub(crate) fn is_needed(&self) -> bool {
        self.depth != Depth::Bits16 || self.peak_dbfs.is_some()
    }
}

/// A WAV file's samples as floats between -1 and 1, the channels interleaved.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Audio {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Read a WAV file of 16-bit or 24-bit integers or 32-bit floats.
pub(crate) fn read(wav: &[u8]) -> Result<Audio, String> {
    if wav.get(..4) != Some(b"RIFF") || wav.get(8..12) != Some(b"WAVE") {
        return Err("not a WAV file".into());
    }
    let (mut format, mut data) = (None, None);
    let mut at = 12;
    while let (Some(id), Some(size)) = (wav.get(at..at + 4), le32(wav, at + 4)) {
        let body = at + 8;
        let end = (body + size as usize).min(wav.len());
        match id {
            b"fmt " => format = Some(&wav[body..end]),
            b"data" => data = Some(&wav[body..end]),
            _ => {}
        }
        at = body + size as usize + (size as usize & 1);
    }
    let (format, data) = format.zip(data).ok_or("the WAV file has no samples")?;
    let (tag, channels) = (le16(format, 0), le16(format, 2));
    let (rate, bits) = (le32(format, 4), le16(format, 14));
    let (Some(tag), Some(channels), Some(rate), Some(bits)) = (tag, channels, rate, bits) else {
        return Err("the WAV file has a short header".into());
    };
    let samples = match (tag, bits) {
        (1, 16) => data
            .chunks_exact(2)
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
            .collect(),
        (1, 24) => data
            .chunks_exact(3)
            .map(|b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0)
            .collect(),
        (3, 32) => data
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect(),
        _ => return Err(format!("{bits}-bit WAV (format {tag}) is not supported")),
    };
    Ok(Audio {
        rate,
        channels,
        samples,
    })
}

/// The highest sample, ignoring the sign.
pub(crate) fn peak(audio: &Audio) -> f32 {
    audio.samples.iter().fold(0.0, |top, s| top.max(s.abs()))
}

/// Turn the track down so its peak is no louder than `dbfs`. A quieter track is left alone.
/// Returns whether the level changed.
pub(crate) fn limit_peak(audio: &mut Audio, dbfs: f64) -> bool {
    let top = f64::from(peak(audio));
    let ceiling = 10f64.powf(dbfs / 20.0);
    if top <= ceiling || top == 0.0 {
        return false;
    }
    let gain = (ceiling / top) as f32;
    audio.samples.iter_mut().for_each(|s| *s *= gain);
    true
}

/// A small deterministic noise source for dither: the same track always gives the same file.
struct Noise(u64);

impl Noise {
    /// A value in (-1, 1) with a triangular spread, which is what dither wants.
    fn triangular(&mut self) -> f32 {
        let mut next = || {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 40) as f32 / 16_777_216.0
        };
        next() - next()
    }
}

/// Write `audio` as a WAV file. Going down to 16 bits adds a little dither (half a step each
/// way) so the rounding does not leave a pattern behind the quiet parts.
pub(crate) fn write(audio: &Audio, depth: Depth) -> Vec<u8> {
    let width = usize::from(depth.bits() / 8);
    let tag: u16 = if depth == Depth::Float32 { 3 } else { 1 };
    let frame = audio.channels * depth.bits() / 8;
    let size = (audio.samples.len() * width) as u32;
    let mut wav = Vec::with_capacity(44 + size as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&tag.to_le_bytes());
    wav.extend_from_slice(&audio.channels.to_le_bytes());
    wav.extend_from_slice(&audio.rate.to_le_bytes());
    wav.extend_from_slice(&(audio.rate * u32::from(frame)).to_le_bytes());
    wav.extend_from_slice(&frame.to_le_bytes());
    wav.extend_from_slice(&depth.bits().to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    for &sample in &audio.samples {
        match depth {
            Depth::Float32 => wav.extend_from_slice(&sample.to_le_bytes()),
            Depth::Bits24 => {
                let value = (f64::from(sample) * 8_388_608.0)
                    .round()
                    .clamp(-8_388_608.0, 8_388_607.0) as i32;
                wav.extend_from_slice(&value.to_le_bytes()[..3]);
            }
            Depth::Bits16 => {
                let scaled = f64::from(sample) * 32768.0 + f64::from(noise.triangular()) * 0.5;
                let value = scaled.round().clamp(-32768.0, 32767.0) as i16;
                wav.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    wav
}

/// Give a finished WAV track the peak level and bit depth the client asked for.
pub(crate) fn finish(wav: &[u8], how: Finish) -> Result<Vec<u8>, String> {
    let mut audio = read(wav)?;
    if let Some(dbfs) = how.peak_dbfs {
        limit_peak(&mut audio, dbfs);
    }
    Ok(write(&audio, how.depth))
}
