use std::{mem, ops::RangeInclusive};

use serde_json::Value;

use crate::capability::MALFORMED;

pub const AUDIO_BOUND: usize = 32 * 1024 * 1024;
pub const RATES: RangeInclusive<u32> = 1000..=384_000;
pub const CHANNELS: RangeInclusive<u16> = 1..=8;

const FORMAT_BOUND: u32 = 1024;
const STREAMED: [u32; 2] = [0, u32::MAX];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    Unsigned8,
    Signed16,
    Signed24,
    Signed32,
    Float32,
}

impl Sample {
    #[must_use]
    pub fn width(self) -> usize {
        match self {
            Self::Unsigned8 => 1,
            Self::Signed16 => 2,
            Self::Signed24 => 3,
            Self::Signed32 | Self::Float32 => 4,
        }
    }

    fn decode(self, bytes: &[u8]) -> f32 {
        let value = match self {
            Self::Unsigned8 => (f64::from(bytes[0]) - 128.0) / 128.0,
            Self::Signed16 => f64::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32_768.0,
            Self::Signed24 => {
                f64::from(i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8) / 8_388_608.0
            }
            Self::Signed32 => {
                f64::from(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
                    / 2_147_483_648.0
            }
            Self::Float32 => {
                let sample = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                return if sample.is_finite() { sample } else { 0.0 };
            }
        };
        narrowed(value)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a decoded sample lies within -1 and 1, where f32 holds every value a sample format gives closely enough to play"
)]
pub(crate) fn narrowed(value: f64) -> f32 {
    value as f32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub sample: Sample,
    pub rate: u32,
    pub channels: u16,
}

impl Layout {
    #[must_use]
    pub fn frame(self) -> usize {
        self.sample.width() * usize::from(self.channels)
    }

    fn checked(self) -> Result<Self, String> {
        if !RATES.contains(&self.rate) {
            return Err(format!(
                "tx.audio failed: the WAV data has {} samples a second, and tx plays {} to {}",
                self.rate,
                RATES.start(),
                RATES.end()
            ));
        }
        if !CHANNELS.contains(&self.channels) {
            return Err(format!(
                "tx.audio failed: the WAV data has {} channels, and tx plays {} to {}",
                self.channels,
                CHANNELS.start(),
                CHANNELS.end()
            ));
        }
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Wav,
    Pcm(Layout),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioRequest {
    pub format: Format,
    pub whole: bool,
}

fn number<T: TryFrom<u64>>(value: &Value, key: &str) -> Option<T> {
    T::try_from(value.get(key)?.as_u64()?).ok()
}

impl AudioRequest {
    pub fn parse(json: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(json).map_err(|_| MALFORMED.to_owned())?;
        let format = match value.get("format").and_then(Value::as_str) {
            Some("wav") => Format::Wav,
            Some("pcm") => {
                let sample = match value.get("encoding").and_then(Value::as_str) {
                    Some("s16le") => Sample::Signed16,
                    Some("f32le") => Sample::Float32,
                    _ => return Err(MALFORMED.to_owned()),
                };
                let rate = number(&value, "rate").filter(|rate| RATES.contains(rate));
                let channels = number(&value, "channels").filter(|count| CHANNELS.contains(count));
                let (Some(rate), Some(channels)) = (rate, channels) else {
                    return Err(MALFORMED.to_owned());
                };
                Format::Pcm(Layout {
                    sample,
                    rate,
                    channels,
                })
            }
            _ => return Err(MALFORMED.to_owned()),
        };
        let whole = value.get("whole").and_then(Value::as_bool) == Some(true);
        Ok(Self { format, whole })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Riff,
    Chunk(Option<Layout>),
    Skip(u64, Option<Layout>),
    Fmt(usize),
    Data(Layout, Option<u64>, u64),
    Trail(u64),
    Tail,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub layout: Layout,
    pub samples: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoder {
    stage: Stage,
    riff: Option<u64>,
    held: Vec<u8>,
}

fn word(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn long(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xFFFE;
const SUBFORMAT: [u8; 14] = [
    0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

const UNBEGUN: &str = "tx.audio failed: the WAV data ends before its samples begin";
const SHORT: &str = "tx.audio failed: the WAV data ends before all of its samples";
const PARTIAL: &str = "tx.audio failed: the data ends part-way through a frame";
const OVERRUN: &str = "tx.audio failed: a chunk of the WAV data runs past the end of its RIFF file";

fn layout(fmt: &[u8]) -> Result<Layout, String> {
    let mut code = word(fmt, 0);
    if code == EXTENSIBLE {
        if fmt.len() < 40 {
            return Err(String::from(
                "tx.audio failed: the WAV data's extensible format chunk is too short",
            ));
        }
        if fmt[26..40] != SUBFORMAT {
            return Err(String::from(
                "tx.audio failed: the WAV data's extensible format names a subformat tx does not play",
            ));
        }
        code = word(fmt, 24);
    }
    let bits = word(fmt, 14);
    let sample = match (code, bits) {
        (PCM, 8) => Sample::Unsigned8,
        (PCM, 16) => Sample::Signed16,
        (PCM, 24) => Sample::Signed24,
        (PCM, 32) => Sample::Signed32,
        (FLOAT, 32) => Sample::Float32,
        _ => {
            return Err(format!(
                "tx.audio failed: the WAV data is in format {code} with {bits} bits a sample, and tx plays only integer samples of 8, 16, 24 or 32 bits and float samples of 32 bits"
            ));
        }
    };
    let layout = Layout {
        sample,
        rate: long(fmt, 4),
        channels: word(fmt, 2),
    }
    .checked()?;
    if usize::from(word(fmt, 12)) != layout.frame() {
        return Err(String::from(
            "tx.audio failed: the WAV data's block alignment does not match its samples and channels",
        ));
    }
    Ok(layout)
}

fn padded(size: u32) -> u64 {
    u64::from(size) + u64::from(size & 1)
}

fn shortened(left: u64, taken: usize) -> u64 {
    left.saturating_sub(u64::try_from(taken).unwrap_or(u64::MAX))
}

fn within(left: u64, available: usize) -> usize {
    usize::try_from(left).map_or(available, |left| left.min(available))
}

fn whole_frames(size: u64, layout: Layout) -> Result<u64, String> {
    if size.is_multiple_of(u64::try_from(layout.frame()).unwrap_or(u64::MAX)) {
        Ok(size)
    } else {
        Err(PARTIAL.to_owned())
    }
}

impl Decoder {
    #[must_use]
    pub fn new(format: Format) -> Self {
        let stage = match format {
            Format::Wav => Stage::Riff,
            Format::Pcm(layout) => Stage::Data(layout, None, 0),
        };
        Self {
            stage,
            riff: None,
            held: Vec::new(),
        }
    }

    #[must_use]
    pub fn layout(&self) -> Option<Layout> {
        match self.stage {
            Stage::Chunk(layout) | Stage::Skip(_, layout) => layout,
            Stage::Data(layout, ..) => Some(layout),
            Stage::Riff | Stage::Fmt(_) | Stage::Trail(_) | Stage::Tail | Stage::Done => None,
        }
    }

    #[must_use]
    pub fn framing(&self) -> bool {
        matches!(self.stage, Stage::Data(..))
    }

    #[must_use]
    pub fn held(&self) -> usize {
        self.held.len()
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Option<Decoded>, String> {
        let joined;
        let input = if self.held.is_empty() {
            bytes
        } else {
            joined = [mem::take(&mut self.held).as_slice(), bytes].concat();
            joined.as_slice()
        };
        let mut at = 0;
        let mut decoded = None;
        while let Some((taken, samples)) = self.step(&input[at..])? {
            at += taken;
            decoded = samples
                .filter(|samples| !samples.samples.is_empty())
                .or(decoded);
        }
        if self.stage != Stage::Done {
            self.held = input[at..].to_vec();
        }
        Ok(decoded)
    }

    pub fn finish(&self) -> Result<(), String> {
        match self.stage {
            Stage::Trail(_) | Stage::Tail | Stage::Done => Ok(()),
            Stage::Data(_, None, _) if self.held.is_empty() => Ok(()),
            Stage::Data(_, None, _) => Err(PARTIAL.to_owned()),
            Stage::Data(_, Some(_), _) => Err(SHORT.to_owned()),
            Stage::Riff | Stage::Chunk(_) | Stage::Skip(..) | Stage::Fmt(_) => {
                Err(UNBEGUN.to_owned())
            }
        }
    }

    fn step(&mut self, held: &[u8]) -> Result<Option<(usize, Option<Decoded>)>, String> {
        let Some((taken, stage, samples)) = self.next(held)? else {
            return Ok(None);
        };
        if self.stage != Stage::Riff {
            self.riff = self.riff.map(|left| shortened(left, taken));
        }
        self.stage = stage;
        Ok(Some((taken, samples)))
    }

    fn next(&mut self, held: &[u8]) -> Result<Option<(usize, Stage, Option<Decoded>)>, String> {
        let stepped = match self.stage {
            Stage::Riff if held.len() < 12 => None,
            Stage::Riff => {
                if &held[0..4] != b"RIFF" || &held[8..12] != b"WAVE" {
                    return Err(String::from(
                        "tx.audio failed: the data does not begin as a RIFF WAVE file",
                    ));
                }
                let size = long(held, 4);
                self.riff = (!STREAMED.contains(&size)).then(|| u64::from(size).saturating_sub(4));
                Some((12, Stage::Chunk(None), None))
            }
            Stage::Chunk(_) if self.riff == Some(0) => return Err(UNBEGUN.to_owned()),
            Stage::Chunk(_) if self.riff.is_some_and(|left| left < 8) => {
                return Err(OVERRUN.to_owned());
            }
            Stage::Chunk(_) if held.len() < 8 => None,
            Stage::Chunk(known) => {
                let after = self.riff.map(|left| left - 8);
                Some((8, chunk(&held[0..4], long(held, 4), known, after)?, None))
            }
            Stage::Skip(0, known) => Some((0, Stage::Chunk(known), None)),
            Stage::Skip(..) if held.is_empty() => None,
            Stage::Skip(left, known) => {
                let taken = within(left, held.len());
                Some((taken, Stage::Skip(shortened(left, taken), known), None))
            }
            Stage::Fmt(size) if held.len() < size + (size & 1) => None,
            Stage::Fmt(size) => Some((
                size + (size & 1),
                Stage::Chunk(Some(layout(&held[..size])?)),
                None,
            )),
            Stage::Data(layout, left, pad) => {
                let frame = layout.frame();
                let available = left.map_or(held.len(), |left| within(left, held.len()));
                let taken = available - available % frame;
                let left = left.map(|left| shortened(left, taken));
                let stage = match (left, self.riff) {
                    (Some(0), None) => Stage::Done,
                    (Some(0), Some(riff)) => Stage::Trail(pad.min(shortened(riff, taken))),
                    _ => Stage::Data(layout, left, pad),
                };
                if taken == 0 && stage == self.stage {
                    return Ok(None);
                }
                let samples = held[..taken]
                    .chunks_exact(layout.sample.width())
                    .map(|bytes| layout.sample.decode(bytes))
                    .collect();
                Some((taken, stage, Some(Decoded { layout, samples })))
            }
            Stage::Trail(0) => Some((0, Stage::Tail, None)),
            Stage::Trail(_) if held.is_empty() => None,
            Stage::Trail(left) => {
                let taken = within(left, held.len());
                Some((taken, Stage::Trail(shortened(left, taken)), None))
            }
            Stage::Tail => match self.riff.unwrap_or_default() {
                0 => Some((0, Stage::Done, None)),
                left if left < 8 => return Err(OVERRUN.to_owned()),
                _ if held.len() < 8 => None,
                left => {
                    let size = padded(long(held, 4));
                    if left - 8 < size {
                        return Err(OVERRUN.to_owned());
                    }
                    Some((8, Stage::Trail(size), None))
                }
            },
            Stage::Done => None,
        };
        Ok(stepped)
    }
}

fn chunk(id: &[u8], size: u32, known: Option<Layout>, after: Option<u64>) -> Result<Stage, String> {
    let data = id == b"data";
    let streamed = data && STREAMED.contains(&size);
    let needed = if data { u64::from(size) } else { padded(size) };
    if !streamed && after.is_some_and(|after| after < needed) {
        return Err(OVERRUN.to_owned());
    }
    match id {
        b"fmt " => {
            if !(16..=FORMAT_BOUND).contains(&size) {
                return Err(format!(
                    "tx.audio failed: the WAV data's format chunk holds {size} bytes, and tx reads one of 16 to {FORMAT_BOUND}"
                ));
            }
            Ok(Stage::Fmt(usize::try_from(size).unwrap_or(usize::MAX)))
        }
        b"data" => {
            let Some(layout) = known else {
                return Err(String::from(
                    "tx.audio failed: the WAV data has no format chunk before its samples",
                ));
            };
            let left = (!streamed).then_some(u64::from(size));
            Ok(Stage::Data(
                layout,
                left.map(|left| whole_frames(left, layout)).transpose()?,
                u64::from(size & 1),
            ))
        }
        _ => Ok(Stage::Skip(padded(size), known)),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AudioRequest, Decoded, Decoder, Format, Layout, OVERRUN, PARTIAL, SHORT, SUBFORMAT, Sample,
        UNBEGUN,
    };
    use crate::capability::MALFORMED;

    fn wav(code: u16, bits: u16, channels: u16, rate: u32, extra: &[u8], data: &[u8]) -> Vec<u8> {
        let width = bits / 8;
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&code.to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&rate.to_le_bytes());
        fmt.extend_from_slice(&(rate * u32::from(width * channels)).to_le_bytes());
        fmt.extend_from_slice(&(width * channels).to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        fmt.extend_from_slice(extra);
        let mut file = Vec::new();
        file.extend_from_slice(b"RIFF\0\0\0\0WAVE");
        file.extend_from_slice(b"fmt ");
        file.extend_from_slice(&u32::try_from(fmt.len()).expect("a size").to_le_bytes());
        file.extend_from_slice(&fmt);
        if fmt.len() % 2 == 1 {
            file.push(0);
        }
        file.extend_from_slice(b"data");
        file.extend_from_slice(&u32::try_from(data.len()).expect("a size").to_le_bytes());
        file.extend_from_slice(data);
        file
    }

    fn layout(sample: Sample, rate: u32, channels: u16) -> Layout {
        Layout {
            sample,
            rate,
            channels,
        }
    }

    fn whole(format: Format, bytes: &[u8]) -> Result<Vec<f32>, String> {
        let mut decoder = Decoder::new(format);
        Ok(decoder
            .push(bytes)?
            .map_or_else(Vec::new, |decoded| decoded.samples))
    }

    fn byte_by_byte(format: Format, bytes: &[u8]) -> Result<Vec<f32>, String> {
        let mut decoder = Decoder::new(format);
        let mut samples = Vec::new();
        for byte in bytes {
            if let Some(decoded) = decoder.push(&[*byte])? {
                samples.extend(decoded.samples);
            }
        }
        Ok(samples)
    }

    #[test]
    fn each_sample_format_decodes_to_the_same_scale() {
        let cases: [(u16, u16, Vec<u8>, Sample); 5] = [
            (1, 8, vec![0, 128, 192], Sample::Unsigned8),
            (
                1,
                16,
                [i16::MIN, 0, 16_384]
                    .iter()
                    .flat_map(|sample| sample.to_le_bytes())
                    .collect(),
                Sample::Signed16,
            ),
            (
                1,
                24,
                vec![0, 0, 0x80, 0, 0, 0, 0, 0, 0x40],
                Sample::Signed24,
            ),
            (
                1,
                32,
                [i32::MIN, 0, 1 << 30]
                    .iter()
                    .flat_map(|sample| sample.to_le_bytes())
                    .collect(),
                Sample::Signed32,
            ),
            (
                3,
                32,
                [-1.0_f32, 0.0, 0.5]
                    .iter()
                    .flat_map(|sample| sample.to_le_bytes())
                    .collect(),
                Sample::Float32,
            ),
        ];
        for (code, bits, data, sample) in cases {
            let file = wav(code, bits, 1, 8000, &[], &data);
            assert_eq!(
                whole(Format::Wav, &file),
                Ok(vec![-1.0, 0.0, 0.5]),
                "{bits}"
            );
            assert_eq!(byte_by_byte(Format::Wav, &file), Ok(vec![-1.0, 0.0, 0.5]));
            let mut decoder = Decoder::new(Format::Wav);
            assert_eq!(decoder.layout(), None);
            assert_eq!(decoder.push(&file[..12]), Ok(None));
            assert_eq!(decoder.layout(), None);
            assert_eq!(decoder.push(&file[12..file.len() - data.len()]), Ok(None));
            assert_eq!(decoder.layout(), Some(layout(sample, 8000, 1)));
        }
    }

    #[test]
    fn a_format_chunk_of_odd_size_is_followed_by_its_pad_byte() {
        let data = 16_384_i16.to_le_bytes();
        let file = wav(1, 16, 1, 8000, &[7], &data);
        assert_eq!(whole(Format::Wav, &file), Ok(vec![0.5]));
        assert_eq!(byte_by_byte(Format::Wav, &file), Ok(vec![0.5]));
    }

    #[test]
    fn a_float_that_is_not_finite_plays_as_silence() {
        let data: Vec<u8> = [f32::NAN, f32::INFINITY, 0.25]
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect();
        let pcm = Format::Pcm(layout(Sample::Float32, 8000, 1));
        assert_eq!(whole(pcm, &data), Ok(vec![0.0, 0.0, 0.25]));
    }

    fn extensible(bits: u16, code: u16) -> Vec<u8> {
        let mut extra = vec![22, 0];
        extra.extend_from_slice(&bits.to_le_bytes());
        extra.extend_from_slice(&[3, 0, 0, 0]);
        extra.extend_from_slice(&code.to_le_bytes());
        extra.extend_from_slice(&SUBFORMAT);
        extra
    }

    #[test]
    fn an_extensible_format_names_its_samples_in_its_subformat() {
        let data: Vec<u8> = [1_i16, -1].iter().flat_map(|s| s.to_le_bytes()).collect();
        let file = wav(0xFFFE, 16, 2, 44_100, &extensible(16, 1), &data);
        assert_eq!(
            whole(Format::Wav, &file),
            Ok(vec![1.0 / 32_768.0, -1.0 / 32_768.0])
        );
        let short = wav(0xFFFE, 16, 2, 44_100, &[0, 0], &data);
        assert_eq!(
            whole(Format::Wav, &short),
            Err(String::from(
                "tx.audio failed: the WAV data's extensible format chunk is too short"
            ))
        );
        let data = 0.5_f32.to_le_bytes();
        let file = wav(0xFFFE, 32, 1, 8000, &extensible(32, 3), &data);
        assert_eq!(whole(Format::Wav, &file), Ok(vec![0.5]));
        for at in 10..24 {
            let mut foreign = extensible(16, 1);
            foreign[at] ^= 0x01;
            let file = wav(0xFFFE, 16, 2, 44_100, &foreign, &[]);
            assert_eq!(
                whole(Format::Wav, &file),
                Err(String::from(
                    "tx.audio failed: the WAV data's extensible format names a subformat tx does not play"
                )),
                "{at}"
            );
        }
    }

    #[test]
    fn frames_split_across_pushes_are_held_until_whole() {
        let pcm = Format::Pcm(layout(Sample::Signed16, 8000, 2));
        let mut decoder = Decoder::new(pcm);
        assert_eq!(decoder.held(), 0);
        assert_eq!(decoder.push(&[0, 64, 0]), Ok(None));
        assert_eq!(decoder.held(), 3);
        assert_eq!(
            decoder.push(&[192, 0, 32]),
            Ok(Some(Decoded {
                layout: layout(Sample::Signed16, 8000, 2),
                samples: vec![0.5, -0.5],
            }))
        );
        assert_eq!(decoder.push(&[]), Ok(None));
        assert_eq!(decoder.layout(), Some(layout(Sample::Signed16, 8000, 2)));
    }

    #[test]
    fn chunks_before_the_samples_are_skipped_and_what_follows_them_is_ignored() {
        let data: Vec<u8> = [16_384_i16, -16_384]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let mut file = wav(1, 16, 1, 8000, &[], &data);
        let at = 12;
        let mut listed = b"LIST\x03\0\0\0abc\0".to_vec();
        listed.extend_from_slice(b"junk\0\0\0\0");
        file.splice(at..at, listed);
        file.extend_from_slice(b"LIST\x04\0\0\0abcd");
        assert_eq!(whole(Format::Wav, &file), Ok(vec![0.5, -0.5]));
        assert_eq!(byte_by_byte(Format::Wav, &file), Ok(vec![0.5, -0.5]));
        let mut decoder = Decoder::new(Format::Wav);
        let mut trimmed = wav(1, 16, 1, 8000, &[], &[]);
        let length = trimmed.len();
        trimmed[length - 4..].copy_from_slice(&2_u32.to_le_bytes());
        trimmed.extend_from_slice(&data);
        assert_eq!(
            decoder
                .push(&trimmed)
                .map(|decoded| decoded.map(|d| d.samples)),
            Ok(Some(vec![0.5]))
        );
        assert_eq!(decoder.push(&data), Ok(None));
        assert_eq!(decoder.layout(), None);
        assert_eq!(decoder.finish(), Ok(()));
        trimmed[length - 4..length].copy_from_slice(&3_u32.to_le_bytes());
        assert_eq!(whole(Format::Wav, &trimmed), Err(PARTIAL.to_owned()));
    }

    fn sized(mut file: Vec<u8>, size: u32) -> Vec<u8> {
        file[4..8].copy_from_slice(&size.to_le_bytes());
        file
    }

    #[test]
    fn the_riff_size_bounds_the_file() {
        let data: Vec<u8> = [16_384_i16, -16_384]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let file = wav(1, 16, 1, 8000, &[], &data);
        let size = u32::try_from(file.len() - 8).expect("a size");
        let mut trailing = sized(file.clone(), size);
        trailing.extend_from_slice(b"LIST\x04\0\0\0abcd");
        assert_eq!(whole(Format::Wav, &trailing), Ok(vec![0.5, -0.5]));
        assert_eq!(byte_by_byte(Format::Wav, &trailing), Ok(vec![0.5, -0.5]));
        let mut streamed = sized(file.clone(), size);
        let length = streamed.len();
        streamed[length - 8..length - 4].copy_from_slice(&0_u32.to_le_bytes());
        let mut decoder = Decoder::new(Format::Wav);
        assert_eq!(
            decoder
                .push(&streamed)
                .map(|decoded| decoded.map(|d| d.samples)),
            Ok(Some(vec![0.5, -0.5]))
        );
        assert_eq!(
            decoder
                .push(&data)
                .map(|decoded| decoded.map(|d| d.samples)),
            Ok(Some(vec![0.5, -0.5]))
        );
        assert_eq!(decoder.finish(), Ok(()));
        let mut empty = wav(1, 16, 1, 8000, &[], &[]);
        empty = sized(empty, size - 4);
        let mut decoder = Decoder::new(Format::Wav);
        assert_eq!(decoder.push(&empty), Ok(None));
        assert_eq!(decoder.finish(), Ok(()));
        let mut odd = sized(file.clone(), size - 1);
        let length = odd.len();
        odd[length - 8..length - 4].copy_from_slice(&0_u32.to_le_bytes());
        assert_eq!(whole(Format::Wav, &odd), Ok(vec![0.5, -0.5]));
        for short in [size - 1, size - 5] {
            assert_eq!(
                whole(Format::Wav, &sized(file.clone(), short)),
                Err(OVERRUN.to_owned()),
                "{short}"
            );
        }
        assert_eq!(
            whole(Format::Wav, &sized(file.clone(), 4 + 23)),
            Err(OVERRUN.to_owned())
        );
        assert_eq!(
            whole(Format::Wav, &sized(file.clone(), 4 + 24)),
            Err(UNBEGUN.to_owned())
        );
        assert_eq!(
            whole(Format::Wav, &sized(file, 4 + 24 + 4)),
            Err(OVERRUN.to_owned())
        );
    }

    #[test]
    fn input_that_ends_early_fails_to_finish() {
        let data: Vec<u8> = [16_384_i16, -16_384]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let file = wav(1, 16, 1, 8000, &[7], &data);
        let finished = |bytes: &[u8]| {
            let mut decoder = Decoder::new(Format::Wav);
            decoder
                .push(bytes)
                .map(drop)
                .and_then(|()| decoder.finish())
        };
        assert_eq!(finished(&file), Ok(()));
        assert_eq!(finished(&file[..file.len() - 1]), Err(SHORT.to_owned()));
        assert_eq!(finished(&file[..file.len() - 2]), Err(SHORT.to_owned()));
        for end in [0, 3, 12, 15, 20, 30, 40] {
            assert_eq!(finished(&file[..end]), Err(UNBEGUN.to_owned()), "{end}");
        }
        let mut listed = b"RIFF\0\0\0\0WAVELIST\x09\0\0\0abc".to_vec();
        assert_eq!(finished(&listed), Err(UNBEGUN.to_owned()));
        listed.extend_from_slice(b"defghi\0");
        assert_eq!(finished(&listed), Err(UNBEGUN.to_owned()));
        let pcm = Format::Pcm(layout(Sample::Signed16, 8000, 2));
        let mut decoder = Decoder::new(pcm);
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(decoder.push(&[0, 64, 0]), Ok(None));
        assert_eq!(decoder.finish(), Err(PARTIAL.to_owned()));
        assert_eq!(
            decoder.push(&[192]).map(|decoded| decoded.is_some()),
            Ok(true)
        );
        assert_eq!(decoder.finish(), Ok(()));
    }

    #[test]
    fn a_streamed_data_size_runs_to_the_end_of_the_input() {
        let data: Vec<u8> = [16_384_i16, -16_384]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        for riff in [0, u32::MAX, 36] {
            for size in [0, u32::MAX] {
                let mut file = sized(wav(1, 16, 1, 8000, &[], &[]), riff);
                let length = file.len();
                file[length - 4..].copy_from_slice(&size.to_le_bytes());
                let mut decoder = Decoder::new(Format::Wav);
                assert_eq!(decoder.push(&file), Ok(None));
                assert_eq!(decoder.finish(), Ok(()));
                for _ in 0..3 {
                    assert_eq!(
                        decoder
                            .push(&data)
                            .map(|decoded| decoded.map(|d| d.samples)),
                        Ok(Some(vec![0.5, -0.5])),
                        "{riff} {size}"
                    );
                }
                assert_eq!(decoder.finish(), Ok(()));
                assert_eq!(decoder.push(&data[..1]), Ok(None));
                assert_eq!(decoder.finish(), Err(PARTIAL.to_owned()));
            }
        }
    }

    #[test]
    fn chunks_after_the_samples_are_checked_up_to_the_riff_length() {
        let samples = [192, 64, 192];
        let unpadded = wav(1, 8, 1, 8000, &[], &samples);
        let mut file = unpadded.clone();
        file.push(0);
        file.extend_from_slice(b"LIST\x03\0\0\0abc\0");
        let size = u32::try_from(file.len() - 8).expect("a size");
        let mut beyond = sized(file.clone(), size);
        beyond.extend_from_slice(b"LIST\xff\xff\xff\xffjunk");
        assert_eq!(whole(Format::Wav, &beyond), Ok(vec![0.5, -0.5, 0.5]));
        assert_eq!(byte_by_byte(Format::Wav, &beyond), Ok(vec![0.5, -0.5, 0.5]));
        let finished = |bytes: &[u8]| {
            let mut decoder = Decoder::new(Format::Wav);
            decoder
                .push(bytes)
                .map(drop)
                .and_then(|()| decoder.finish())
        };
        assert_eq!(finished(&beyond), Ok(()));
        assert_eq!(finished(&beyond[..file.len() - 2]), Ok(()));
        assert_eq!(finished(&beyond[..file.len() - 9]), Ok(()));
        for short in [size - 1, size - 6] {
            assert_eq!(
                whole(Format::Wav, &sized(file.clone(), short)),
                Err(OVERRUN.to_owned()),
                "{short}"
            );
            assert_eq!(
                byte_by_byte(Format::Wav, &sized(file.clone(), short)),
                Err(OVERRUN.to_owned()),
                "{short}"
            );
        }
        let size = u32::try_from(unpadded.len() - 8).expect("a size");
        let mut unpadded = sized(unpadded, size);
        unpadded.extend_from_slice(b"\0LIST\xff\xff\xff\xff");
        assert_eq!(whole(Format::Wav, &unpadded), Ok(vec![0.5, -0.5, 0.5]));
        assert_eq!(finished(&unpadded), Ok(()));
    }

    #[test]
    fn a_wav_tx_cannot_play_is_refused_with_its_reason() {
        let data = [0, 0];
        let refused = |file: &[u8]| whole(Format::Wav, file).err();
        assert_eq!(
            refused(b"RIFX\0\0\0\0WAVE"),
            Some(String::from(
                "tx.audio failed: the data does not begin as a RIFF WAVE file"
            ))
        );
        assert_eq!(
            refused(b"RIFF\0\0\0\0AVI "),
            Some(String::from(
                "tx.audio failed: the data does not begin as a RIFF WAVE file"
            ))
        );
        assert_eq!(
            refused(&wav(2, 4, 1, 8000, &[], &data)),
            Some(String::from(
                "tx.audio failed: the WAV data is in format 2 with 4 bits a sample, and tx plays only integer samples of 8, 16, 24 or 32 bits and float samples of 32 bits"
            ))
        );
        assert_eq!(
            refused(&wav(3, 64, 1, 8000, &[], &data)),
            Some(String::from(
                "tx.audio failed: the WAV data is in format 3 with 64 bits a sample, and tx plays only integer samples of 8, 16, 24 or 32 bits and float samples of 32 bits"
            ))
        );
        assert_eq!(
            refused(&wav(1, 16, 1, 999, &[], &data)),
            Some(String::from(
                "tx.audio failed: the WAV data has 999 samples a second, and tx plays 1000 to 384000"
            ))
        );
        assert_eq!(
            refused(&wav(1, 16, 9, 8000, &[], &data)),
            Some(String::from(
                "tx.audio failed: the WAV data has 9 channels, and tx plays 1 to 8"
            ))
        );
        assert_eq!(
            refused(&wav(1, 16, 0, 8000, &[], &data)),
            Some(String::from(
                "tx.audio failed: the WAV data has 0 channels, and tx plays 1 to 8"
            ))
        );
        let mut misaligned = wav(1, 16, 1, 8000, &[], &data);
        misaligned[32] = 3;
        assert_eq!(
            refused(&misaligned),
            Some(String::from(
                "tx.audio failed: the WAV data's block alignment does not match its samples and channels"
            ))
        );
        for size in [15_u32, 1025] {
            let mut file = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
            file.extend_from_slice(&size.to_le_bytes());
            assert_eq!(
                refused(&file),
                Some(format!(
                    "tx.audio failed: the WAV data's format chunk holds {size} bytes, and tx reads one of 16 to 1024"
                ))
            );
        }
        assert_eq!(
            refused(b"RIFF\0\0\0\0WAVEdata\x02\0\0\0\0\0"),
            Some(String::from(
                "tx.audio failed: the WAV data has no format chunk before its samples"
            ))
        );
    }

    #[test]
    fn an_audio_request_names_its_format_and_whether_its_data_is_whole() {
        let pcm = |sample| {
            Format::Pcm(Layout {
                sample,
                rate: 24_000,
                channels: 1,
            })
        };
        for (json, parsed) in [
            (
                r#"{"format": "wav"}"#,
                AudioRequest {
                    format: Format::Wav,
                    whole: false,
                },
            ),
            (
                r#"{"format": "wav", "whole": true}"#,
                AudioRequest {
                    format: Format::Wav,
                    whole: true,
                },
            ),
            (
                r#"{"format": "pcm", "encoding": "s16le", "rate": 24000, "channels": 1}"#,
                AudioRequest {
                    format: pcm(Sample::Signed16),
                    whole: false,
                },
            ),
            (
                r#"{"format": "pcm", "encoding": "f32le", "rate": 24000, "channels": 1}"#,
                AudioRequest {
                    format: pcm(Sample::Float32),
                    whole: false,
                },
            ),
        ] {
            assert_eq!(AudioRequest::parse(json), Ok(parsed), "{json}");
        }
        for json in [
            "not json",
            "{}",
            r#"{"format": "mp3"}"#,
            r#"{"format": "pcm", "encoding": "u8", "rate": 8000, "channels": 1}"#,
            r#"{"format": "pcm", "encoding": "s16le", "rate": 999, "channels": 1}"#,
            r#"{"format": "pcm", "encoding": "s16le", "rate": 8000, "channels": 0}"#,
            r#"{"format": "pcm", "encoding": "s16le", "rate": 8000, "channels": 65536}"#,
            r#"{"format": "pcm", "encoding": "s16le", "channels": 1}"#,
        ] {
            assert_eq!(
                AudioRequest::parse(json),
                Err(MALFORMED.to_owned()),
                "{json}"
            );
        }
    }
}
