use std::{collections::VecDeque, mem};

use crate::{
    capability::UNKNOWN,
    sound::{AUDIO_BOUND, Decoded, Decoder, Format, Layout, narrowed},
};

pub const ENDED: &str = "ended";
pub const STOPPED: &str = "stopped";
pub const OVER: &str = "tx.audio failed: the playback has ended";
pub const CLOSED: &str = "tx.audio failed: the input of the playback is closed";

#[must_use]
pub fn over_bound() -> String {
    format!(
        "tx.audio failed: more than {AUDIO_BOUND} bytes written to the playback are waiting to be played"
    )
}

pub type Whole = (Option<Decoded>, usize);

pub fn finished(format: Format, bytes: &[u8]) -> Result<Whole, String> {
    let charge = bytes.len().max(1);
    if charge > AUDIO_BOUND {
        return Err(over_bound());
    }
    let mut decoder = Decoder::new(format);
    let samples = decoder.push(bytes)?;
    decoder.finish()?;
    Ok((samples, charge))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Unasked,
    Awaited(u32),
    Answered,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub samples: Vec<f32>,
    pub channels: u16,
    pub frames: usize,
    pub charge: usize,
}

pub(crate) fn blended(now: &[f32], next: &[f32], phase: u32, to: u32, out: &mut Vec<f32>) {
    let weight = f64::from(phase) / f64::from(to);
    let next = if next.is_empty() { now } else { next };
    out.extend(now.iter().zip(next).map(|(now, next)| {
        narrowed(f64::from(*now) + (f64::from(*next) - f64::from(*now)) * weight)
    }));
}

pub(crate) fn stepped(phase: u32, from: u32, to: u32) -> (u32, u32) {
    let position = u64::from(phase) + u64::from(from);
    let to = u64::from(to.max(1));
    (
        u32::try_from(position % to).unwrap_or_default(),
        u32::try_from(position / to).unwrap_or(u32::MAX),
    )
}

#[must_use]
pub fn resumed(next: u64, now: u64, lead: u64, idle: bool) -> u64 {
    if idle || next < now {
        next.max(now.saturating_add(lead))
    } else {
        next
    }
}

struct Chunk {
    samples: Vec<f32>,
    head: usize,
    tail: usize,
}

#[derive(Default)]
struct Frame {
    samples: Vec<f32>,
    charge: usize,
}

impl Frame {
    fn fill(&mut self, chunks: &mut VecDeque<Chunk>, cursor: &mut usize, width: usize) {
        self.samples.clear();
        self.charge = 0;
        let Some(chunk) = chunks.front() else {
            return;
        };
        if *cursor == 0 {
            self.charge = chunk.head;
        }
        self.samples
            .extend(chunk.samples.iter().skip(*cursor).take(width).copied());
        *cursor += width;
        if *cursor >= chunk.samples.len() {
            self.charge += chunk.tail;
            *cursor = 0;
            chunks.pop_front();
        }
    }
}

pub struct Track {
    decoder: Option<Decoder>,
    pending: usize,
    covered: usize,
    carried: usize,
    chunks: VecDeque<Chunk>,
    cursor: usize,
    layout: Option<Layout>,
    to: u32,
    phase: u32,
    steps: u32,
    current: Frame,
    ahead: Frame,
    released: usize,
    queued: usize,
    scheduled: usize,
    over: Option<&'static str>,
    wait: Wait,
}

impl Track {
    fn new(decoder: Option<Decoder>, to: u32) -> Self {
        Self {
            decoder,
            pending: 0,
            covered: 0,
            carried: 0,
            chunks: VecDeque::new(),
            cursor: 0,
            layout: None,
            to: to.max(1),
            phase: 0,
            steps: 0,
            current: Frame::default(),
            ahead: Frame::default(),
            released: 0,
            queued: 0,
            scheduled: 0,
            over: None,
            wait: Wait::Unasked,
        }
    }

    #[must_use]
    pub fn streamed(format: Format, to: u32) -> Self {
        Self::new(Some(Decoder::new(format)), to)
    }

    #[must_use]
    pub fn whole((decoded, charge): Whole, to: u32) -> Self {
        let mut track = Self::new(None, to);
        match decoded {
            Some(Decoded { layout, samples }) => {
                track.layout = Some(layout);
                track.chunks.push_back(Chunk {
                    samples,
                    head: 0,
                    tail: charge,
                });
                track.queued = charge;
            }
            None => track.over = Some(ENDED),
        }
        track
    }

    #[must_use]
    pub fn over(&self) -> Option<&'static str> {
        self.over
    }

    fn admitted(&self, charge: usize) -> Result<(), String> {
        match self.over {
            Some(_) => Err(OVER.to_owned()),
            None if self.queued.saturating_add(charge) > AUDIO_BOUND => Err(over_bound()),
            None => Ok(()),
        }
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let charge = bytes.len().max(1);
        self.admitted(charge)?;
        let decoder = self.decoder.as_mut().ok_or(CLOSED.to_owned())?;
        let before = decoder.held();
        let pushed = match decoder.push(bytes) {
            Ok(pushed) => pushed,
            Err(reason) => {
                self.stop();
                return Err(reason);
            }
        };
        let framing = decoder.framing();
        let held = decoder.held();
        let partial = framing && held > 0;
        let chunked = pushed.is_some();
        let consumed = (before + bytes.len()).saturating_sub(held);
        self.covered = if partial || chunked {
            held
        } else {
            self.covered.saturating_sub(consumed)
        };
        let header = held.saturating_sub(self.covered);
        let pending = mem::replace(&mut self.pending, header);
        self.queued = (self.queued + header).saturating_sub(pending);
        if let Some(Decoded { layout, samples }) = pushed {
            self.layout = Some(layout);
            self.chunks.push_back(Chunk {
                samples,
                head: mem::take(&mut self.carried),
                tail: if partial { 0 } else { charge },
            });
        }
        if partial {
            self.carried += charge;
        }
        if partial || chunked {
            self.queued += charge;
        }
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), String> {
        let Some(decoder) = self.decoder.take() else {
            return Ok(());
        };
        if let Err(reason) = decoder.finish() {
            self.stop();
            return Err(reason);
        }
        self.drained();
        Ok(())
    }

    pub fn stop(&mut self) {
        self.end(STOPPED);
    }

    fn end(&mut self, over: &'static str) {
        if self.over.is_some() {
            return;
        }
        self.over = Some(over);
        self.decoder = None;
        self.chunks = VecDeque::new();
        self.current = Frame::default();
        self.ahead = Frame::default();
        self.pending = 0;
        self.covered = 0;
        self.carried = 0;
        self.released = 0;
        self.queued = 0;
        self.scheduled = 0;
    }

    fn drained(&mut self) {
        let empty = self.chunks.is_empty()
            && self.current.samples.is_empty()
            && self.ahead.samples.is_empty();
        if self.decoder.is_none() && empty && self.scheduled == 0 {
            self.end(ENDED);
        }
    }

    pub fn segment(&mut self, most: usize) -> Option<Segment> {
        if self.over.is_some() {
            return None;
        }
        let Some(layout) = self.layout else {
            self.drained();
            return None;
        };
        let mut samples = Vec::with_capacity(most.saturating_mul(usize::from(layout.channels)));
        let mut frames = 0;
        while frames < most && self.frame(layout, &mut samples) {
            frames += 1;
        }
        if frames == 0 {
            self.drained();
            return None;
        }
        self.scheduled += 1;
        Some(Segment {
            samples,
            channels: layout.channels,
            frames,
            charge: mem::take(&mut self.released),
        })
    }

    fn frame(&mut self, layout: Layout, out: &mut Vec<f32>) -> bool {
        let width = usize::from(layout.channels);
        let to = self.to;
        loop {
            if self.current.samples.is_empty() {
                self.current.fill(&mut self.chunks, &mut self.cursor, width);
                if self.current.samples.is_empty() {
                    return false;
                }
            }
            if self.ahead.samples.is_empty() {
                self.ahead.fill(&mut self.chunks, &mut self.cursor, width);
                if self.ahead.samples.is_empty() && self.decoder.is_some() {
                    return false;
                }
            }
            if self.steps == 0 {
                break;
            }
            self.steps -= 1;
            self.released += self.current.charge;
            mem::swap(&mut self.current, &mut self.ahead);
            self.ahead.samples.clear();
            self.ahead.charge = 0;
        }
        blended(
            &self.current.samples,
            &self.ahead.samples,
            self.phase,
            to,
            out,
        );
        (self.phase, self.steps) = stepped(self.phase, layout.rate, to);
        true
    }

    pub fn played(&mut self, charge: usize) {
        if self.over.is_some() {
            return;
        }
        self.scheduled = self.scheduled.saturating_sub(1);
        self.queued = self.queued.saturating_sub(charge);
        self.drained();
    }

    pub fn wait(&mut self, id: u32) -> Result<(), String> {
        if self.wait != Wait::Unasked {
            return Err(UNKNOWN.to_owned());
        }
        self.wait = Wait::Awaited(id);
        Ok(())
    }

    pub fn answer(&mut self) -> Option<(u32, &'static str)> {
        let (Wait::Awaited(id), Some(over)) = (self.wait, self.over) else {
            return None;
        };
        self.wait = Wait::Answered;
        Some((id, over))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CLOSED, ENDED, OVER, STOPPED, Segment, Track, finished, over_bound, resumed, stepped,
    };
    use crate::{
        capability::UNKNOWN,
        sound::{AUDIO_BOUND, Format, Layout, Sample},
    };

    fn samples(values: &[i16]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    fn pcm(rate: u32, channels: u16) -> Format {
        Format::Pcm(Layout {
            sample: Sample::Signed16,
            rate,
            channels,
        })
    }

    fn sized(riff: u32, size: u32) -> Vec<u8> {
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&riff.to_le_bytes());
        file.extend_from_slice(
            b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data",
        );
        file.extend_from_slice(&size.to_le_bytes());
        file
    }

    fn wav(data: &[u8]) -> Vec<u8> {
        let mut file = sized(0, u32::MAX);
        file.extend_from_slice(data);
        file
    }

    fn segment(samples: &[f32], charge: usize) -> Segment {
        Segment {
            samples: samples.to_vec(),
            channels: 1,
            frames: samples.len(),
            charge,
        }
    }

    fn drained(track: &mut Track, most: usize) -> Vec<Segment> {
        std::iter::from_fn(|| track.segment(most)).collect()
    }

    #[test]
    fn whole_data_plays_in_segments_and_ends_once_every_segment_has_played() {
        let whole = finished(pcm(8000, 1), &samples(&[16_384, -16_384, 8192]));
        let mut track = Track::whole(whole.expect("whole data"), 8000);
        assert_eq!(track.segment(2), Some(segment(&[0.5, -0.5], 0)));
        assert_eq!(track.segment(2), Some(segment(&[0.25], 6)));
        assert_eq!(track.segment(2), None);
        assert_eq!(track.wait(7), Ok(()));
        track.played(0);
        assert_eq!((track.over(), track.queued), (None, 6));
        assert_eq!(track.answer(), None);
        track.played(6);
        assert_eq!((track.over(), track.queued), (Some(ENDED), 0));
        assert_eq!(track.answer(), Some((7, ENDED)));
        assert_eq!(track.answer(), None);
        assert_eq!(track.wait(8), Err(UNKNOWN.to_owned()));
        assert_eq!(track.write(&[0, 0]), Err(OVER.to_owned()));
        track.played(1);
        assert_eq!(track.segment(2), None);
    }

    #[test]
    fn empty_whole_data_has_ended_at_once() {
        let whole = finished(Format::Wav, &wav(&[])).expect("an empty file");
        let mut track = Track::whole(whole, 48_000);
        assert_eq!(track.over(), Some(ENDED));
        assert_eq!(track.segment(10), None);
        track.stop();
        assert_eq!(track.over(), Some(ENDED));
    }

    #[test]
    fn a_wav_written_in_pieces_plays_a_sample_split_between_writes() {
        let mut track = Track::streamed(Format::Wav, 8000);
        let file = wav(&samples(&[16_384, -8192]));
        assert_eq!(track.write(&file[..10]), Ok(()));
        assert_eq!(track.segment(10), None);
        assert_eq!(track.queued, 10);
        assert_eq!(track.write(&file[10..45]), Ok(()));
        assert_eq!(track.queued, 35);
        assert_eq!(track.write(&[]), Ok(()));
        assert_eq!(track.write(&file[45..]), Ok(()));
        assert_eq!(track.queued, 39);
        assert_eq!(track.segment(10), Some(segment(&[0.5], 36)));
        assert_eq!(track.write(&samples(&[4096])), Ok(()));
        assert_eq!(track.segment(10), Some(segment(&[-0.25], 3)));
        assert_eq!(track.close(), Ok(()));
        assert_eq!(track.close(), Ok(()));
        assert_eq!(track.write(&[0, 0]), Err(CLOSED.to_owned()));
        assert_eq!(track.segment(10), Some(segment(&[0.125], 2)));
        assert_eq!(track.segment(10), None);
        assert_eq!(track.queued, 41);
        for charge in [36, 3] {
            track.played(charge);
            assert_eq!(track.over(), None);
        }
        assert_eq!(track.queued, 2);
        track.played(2);
        assert_eq!(track.over(), Some(ENDED));
    }

    #[test]
    fn input_not_yet_played_is_bounded_and_recovers_once_played() {
        let mut track = Track::streamed(pcm(8000, 1), 8000);
        assert_eq!(track.write(&samples(&[16_384])), Ok(()));
        assert_eq!(track.write(&vec![0; AUDIO_BOUND - 2]), Ok(()));
        assert_eq!(track.write(&[]), Err(over_bound()));
        assert_eq!(track.over(), None);
        assert_eq!(track.segment(1), Some(segment(&[0.5], 0)));
        assert_eq!(track.segment(1), Some(segment(&[0.0], 2)));
        track.played(0);
        assert_eq!(track.write(&[0]), Err(over_bound()));
        track.played(2);
        assert_eq!(track.write(&[0, 0]), Ok(()));
        assert_eq!(track.write(&[0]), Err(over_bound()));
        assert_eq!(
            finished(pcm(8000, 1), &vec![0; AUDIO_BOUND + 1]),
            Err(over_bound())
        );
    }

    #[test]
    fn a_write_ending_part_way_through_a_frame_stays_charged_whole_until_that_frame_plays() {
        let mut track = Track::streamed(pcm(8000, 1), 8000);
        let bytes = samples(&[16_384, 0, -16_384]);
        assert_eq!(track.write(&bytes[..3]), Ok(()));
        assert_eq!(track.queued, 3);
        assert_eq!(track.segment(1), None);
        assert_eq!(track.write(&vec![0; AUDIO_BOUND - 2]), Err(over_bound()));
        assert_eq!(track.write(&bytes[3..5]), Ok(()));
        assert_eq!(track.write(&bytes[5..]), Ok(()));
        assert_eq!(track.queued, 6);
        assert_eq!(track.segment(1), Some(segment(&[0.5], 0)));
        assert_eq!(track.segment(1), Some(segment(&[0.0], 0)));
        track.played(0);
        track.played(0);
        assert_eq!(track.queued, 6);
        assert_eq!(track.close(), Ok(()));
        assert_eq!(drained(&mut track, 1), [segment(&[-0.5], 3)]);
        track.played(3);
        assert_eq!((track.over(), track.queued), (Some(ENDED), 0));
    }

    #[test]
    fn data_tx_cannot_decode_rejects_and_stops_the_playback() {
        let refused = "tx.audio failed: the data does not begin as a RIFF WAVE file";
        assert_eq!(
            finished(Format::Wav, b"not a wav file"),
            Err(refused.to_owned())
        );
        let mut track = Track::streamed(Format::Wav, 44_100);
        assert_eq!(track.wait(1), Ok(()));
        assert_eq!(track.write(b"RIFF"), Ok(()));
        assert_eq!(track.write(b"\0\0\0\0AVI "), Err(refused.to_owned()));
        assert_eq!(track.over(), Some(STOPPED));
        assert_eq!(track.write(b"RIFF"), Err(OVER.to_owned()));
        assert_eq!(track.answer(), Some((1, STOPPED)));
    }

    #[test]
    fn input_closed_incomplete_stops_and_input_closed_empty_ends() {
        let partial = "tx.audio failed: the data ends part-way through a frame";
        assert_eq!(
            finished(pcm(8000, 1), &samples(&[16_384, 0])[..3]),
            Err(partial.to_owned())
        );
        let mut track = Track::streamed(pcm(8000, 1), 8000);
        assert_eq!(track.write(&samples(&[16_384, 0])[..3]), Ok(()));
        assert_eq!(track.close(), Err(partial.to_owned()));
        assert_eq!((track.over(), track.queued), (Some(STOPPED), 0));
        let mut track = Track::streamed(Format::Wav, 8000);
        assert_eq!(
            track.close(),
            Err(String::from(
                "tx.audio failed: the WAV data ends before its samples begin"
            ))
        );
        assert_eq!(track.over(), Some(STOPPED));
        let mut track = Track::streamed(pcm(8000, 1), 8000);
        assert_eq!(track.segment(10), None);
        assert_eq!(track.over(), None);
        assert_eq!(track.close(), Ok(()));
        assert_eq!(track.over(), Some(ENDED));
    }

    #[test]
    fn a_stop_silences_what_is_queued_and_a_stop_after_the_end_changes_nothing() {
        let mut track = Track::streamed(pcm(8000, 1), 8000);
        assert_eq!(track.write(&samples(&[16_384; 100])), Ok(()));
        assert!(track.segment(10).is_some());
        track.stop();
        track.stop();
        assert_eq!((track.over(), track.queued), (Some(STOPPED), 0));
        assert_eq!(track.segment(10), None);
        track.played(0);
        assert_eq!(track.close(), Ok(()));
        assert_eq!(track.over(), Some(STOPPED));
        let whole = finished(pcm(8000, 1), &samples(&[16_384])).expect("whole data");
        let mut track = Track::whole(whole, 8000);
        assert_eq!(drained(&mut track, 10).len(), 1);
        track.played(2);
        track.stop();
        assert_eq!(track.over(), Some(ENDED));
    }

    fn ramp(frames: usize, channels: u16) -> Vec<i16> {
        let width = i64::try_from(frames).expect("a count");
        (0..frames)
            .flat_map(|frame| {
                let at = i64::try_from(frame).expect("a frame");
                let value = i16::try_from(-16_384 + 32_768 * at / width).expect("a sample");
                (0..channels).map(move |channel| if channel == 0 { value } else { -value })
            })
            .collect()
    }

    fn expected(input: &[i16], channels: usize, from: u64, to: u64, frame: u64) -> Vec<f64> {
        let last = input.len() / channels - 1;
        let position = frame * from;
        let index = usize::try_from(position / to).expect("an index");
        let next = (index + 1).min(last);
        let weight = f64::from(u32::try_from(position % to).expect("a phase"))
            / f64::from(u32::try_from(to).expect("a rate"));
        (0..channels)
            .map(|channel| {
                let now = f64::from(input[index * channels + channel]) / 32_768.0;
                let then = f64::from(input[next * channels + channel]) / 32_768.0;
                now + (then - now) * weight
            })
            .collect()
    }

    #[test]
    fn the_lowest_and_highest_rates_convert_continuously_into_common_device_rates() {
        for (from, channels) in [(1000_u32, 2_u16), (384_000, 1)] {
            for to in [1000_u32, 44_100, 48_000, 384_000] {
                let input = ramp(usize::try_from(from).expect("a count"), channels);
                let bytes = samples(&input);
                let mut track = Track::streamed(pcm(from, channels), to);
                let mut played = Vec::new();
                for piece in bytes.chunks(1001) {
                    assert_eq!(track.write(piece), Ok(()));
                    played.extend(drained(
                        &mut track,
                        usize::try_from(to / 10).expect("a count"),
                    ));
                }
                assert_eq!(track.close(), Ok(()));
                played.extend(drained(
                    &mut track,
                    usize::try_from(to / 10).expect("a count"),
                ));
                let width = usize::from(channels);
                let output: Vec<f32> = played
                    .iter()
                    .flat_map(|segment| segment.samples.clone())
                    .collect();
                assert_eq!(
                    output.len(),
                    usize::try_from(to).expect("a count") * width,
                    "{from} into {to}"
                );
                for (frame, got) in output.chunks(width).enumerate() {
                    let frame = u64::try_from(frame).expect("a frame");
                    let wanted = expected(&input, width, u64::from(from), u64::from(to), frame);
                    for (got, wanted) in got.iter().zip(wanted) {
                        assert!(
                            (f64::from(*got) - wanted).abs() < 1e-6,
                            "{from} into {to} at {frame}: {got} for {wanted}"
                        );
                    }
                }
                for segment in &played {
                    assert_eq!(segment.samples.len(), segment.frames * width);
                    assert_eq!(track.over(), None);
                    track.played(segment.charge);
                }
                assert_eq!((track.over(), track.queued), (Some(ENDED), 0));
            }
        }
    }

    #[test]
    fn conversion_between_the_lowest_and_highest_rates_keeps_its_position_over_long_playbacks() {
        for (from, to) in [
            (1000_u32, 384_000_u32),
            (384_000, 1000),
            (383_999, 48_000),
            (384_000, 44_100),
        ] {
            let outputs = u64::from(to) * 30;
            let mut phase = 0;
            let mut consumed = 0_u64;
            for _ in 0..outputs {
                let (next, steps) = stepped(phase, from, to);
                assert!(next < to);
                phase = next;
                consumed += u64::from(steps);
            }
            let position = outputs * u64::from(from);
            assert_eq!(consumed, position / u64::from(to), "{from} into {to}");
            assert_eq!(
                u64::from(phase),
                position % u64::from(to),
                "{from} into {to}"
            );
        }
        assert_eq!(stepped(383_999, 384_000, 384_000), (383_999, 1));
        assert_eq!(stepped(999, 384_000, 1000), (999, 384));
        assert_eq!(stepped(0, 1000, 0), (0, 1000));
    }

    #[test]
    fn an_expired_cursor_restarts_ahead_of_the_clock_so_segments_never_overlap() {
        assert_eq!(resumed(0, 0, 960, true), 960);
        assert_eq!(resumed(4800, 1000, 960, true), 4800);
        assert_eq!(resumed(4800, 1000, 960, false), 4800);
        assert_eq!(resumed(4800, 4800, 960, false), 4800);
        assert_eq!(resumed(4800, 9000, 960, false), 9960);
        let mut end = 0;
        for (now, idle) in [
            (0, true),
            (100, false),
            (4000, false),
            (20_000, false),
            (20_100, false),
            (50_000, true),
        ] {
            let at = resumed(end, now, 960, idle);
            assert!(at >= end && at >= now, "{at} at {now}");
            end = at + 4800;
        }
    }

    #[test]
    fn bytes_held_after_the_samples_are_charged_once() {
        let mut track = Track::streamed(Format::Wav, 8000);
        assert_eq!(track.write(&sized(50, 4)), Ok(()));
        assert_eq!(track.queued, 0);
        let mut piece = samples(&[16_384, -16_384]);
        piece.extend_from_slice(b"LI");
        assert_eq!(track.write(&piece), Ok(()));
        assert_eq!(track.queued, 6);
        assert_eq!(track.write(b"ST"), Ok(()));
        assert_eq!(track.queued, 8);
        assert_eq!(track.write(&[1, 0, 0, 0]), Ok(()));
        assert_eq!(track.queued, 6);
        assert_eq!(track.write(&[7, 0]), Ok(()));
        assert_eq!(track.queued, 6);
        assert_eq!(track.close(), Ok(()));
        let charges: usize = drained(&mut track, 10)
            .iter()
            .map(|segment| segment.charge)
            .sum();
        assert_eq!(charges, 6);
        track.played(charges);
        assert_eq!((track.over(), track.queued), (Some(ENDED), 0));
    }

    #[test]
    fn a_trailing_chunk_header_split_at_the_bound_leaves_room_for_its_rest() {
        let size = AUDIO_BOUND - 8;
        let data = u32::try_from(size).expect("a size");
        let mut track = Track::streamed(Format::Wav, 8000);
        assert_eq!(track.write(&sized(data + 44, data)), Ok(()));
        let mut piece = vec![0; size];
        piece.extend_from_slice(b"LIST");
        assert_eq!(track.write(&piece), Ok(()));
        assert_eq!(track.queued, AUDIO_BOUND - 4);
        assert_eq!(track.write(&[0; 4]), Ok(()));
        assert_eq!(track.queued, AUDIO_BOUND - 4);
        assert_eq!(track.write(&[0; 5]), Err(over_bound()));
        assert_eq!(track.over(), None);
    }
}
