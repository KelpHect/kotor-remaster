use std::sync::LazyLock;

use ke_formats::FormatError;

use crate::bits::Bits;
use crate::container::{AudioPacket, AudioTrack};
use crate::cosine::CosineTransform;
use crate::{MovieError, Result};

/// Where the bands of hearing start, in hertz (0x30059050). Each has a volume of its own in every block.
const BANDS: [u32; 25] = [
    0, 100, 200, 300, 400, 510, 630, 770, 920, 1080, 1270, 1480, 1720, 2000, 2320, 2700, 3150, 3700, 4400, 5300, 6400,
    7700, 9500, 12000, 15500,
];

/// How many groups of coefficients have the same number of bits (0x30059040).
const GROUP_RUNS: [usize; 16] = [2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 32, 64];

/// How many coefficients are a group.
const GROUP: usize = 8;

/// Two blocks share this part of their samples, in which the sound goes over from one to the next.
const OVERLAP: usize = 16;

/// The volumes of a band, which are steps of 0.0664 in the exponent of 10 (0x3001adf0).
static VOLUMES: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|step| 10_f64.powf(step as f64 * f64::from(0.0664_f32)) as f32));

/// Decodes the sound of one track, packet after packet. Doesn't allocate after the start.
#[derive(Debug)]
pub struct AudioDecoder {
    channels: usize,
    /// How many samples a block has for each channel, with those it shares.
    size: usize,
    /// The coefficient at which each band starts, and the size of a block.
    bands: Vec<usize>,
    transform: CosineTransform,
    coefficients: Vec<f32>,
    /// The samples of the current block, channel beside channel like all sound that leaves the decoder.
    block: Vec<f32>,
    /// The end of the block before, which goes over into this one. Empty at the start.
    end_before: Vec<f32>,
}

impl AudioDecoder {
    /// Prepares for the packets of `track` (0x3001b0c0).
    pub fn new(track: &AudioTrack) -> Self {
        let size = match track.rate {
            ..22050 => 512,
            22050..44100 => 1024,
            44100.. => 2048,
        };
        let highest = track.rate.div_ceil(2);
        let edge = |hertz: &u32| 2 * (size / 2 * *hertz as usize / highest as usize).max(1);
        let bands = BANDS.iter().filter(|hertz| **hertz < highest).map(edge).chain([size]).collect();
        let samples = size * track.channels;
        Self {
            channels: track.channels,
            size,
            bands,
            transform: CosineTransform::new(size),
            coefficients: vec![0.0; size],
            block: vec![0.0; samples],
            end_before: Vec::with_capacity(samples / OVERLAP),
        }
    }

    /// Forgets the packet before. The next one has to be the first of the track, or one whose first samples don't matter.
    pub fn restart(&mut self) {
        self.end_before.clear();
    }

    /// How many samples of a block are mixed with the block before.
    pub(crate) fn shared(&self) -> usize {
        self.size / OVERLAP
    }

    /// Decodes `packet` and appends its samples to `output`, left and right. A single channel goes to both sides.
    ///
    /// The samples are those of the original before it rounds them to 16 bits, where 1 stands for 32768.
    ///
    /// # Errors
    ///
    /// Fails when the packet is damaged.
    pub fn decode(&mut self, packet: &AudioPacket<'_>, output: &mut impl Extend<[f32; 2]>) -> Result<()> {
        let mut left = packet.samples;
        let mut start = 0;
        while left > 0 {
            let mut bits = Bits::new(packet.blocks.get(start..).unwrap_or_default());
            self.decode_block(&mut bits);
            if bits.is_past_end() {
                return Err(error(packet.blocks.len(), "the sound is cut off"));
            }
            start += bits.next_word();
            // The end of the block waits for the next one, and the last packet of a movie ends with the pictures.
            let count = (self.size - self.shared()).min(left);
            let (samples, end) = self.block.split_at((self.size - self.shared()) * self.channels);
            output.extend(samples.chunks(self.channels).take(count).map(|both| [both[0], both[self.channels - 1]]));
            left -= count;
            self.end_before.clear();
            self.end_before.extend_from_slice(end);
        }
        Ok(())
    }

    /// Decodes a block (0x3001adf0) and lets the one before go over into it (0x3001b3a0).
    fn decode_block(&mut self, bits: &mut Bits<'_>) {
        // 1 in the samples is 32768 in 16 bits.
        let scale = 2.0 / (self.size as f32).sqrt() / 32768.0;
        // Nothing uses the first two bits.
        bits.read(2);
        for channel in 0..self.channels {
            self.read_coefficients(bits);
            let block = &mut self.block;
            let channels = self.channels;
            self.transform.run(&self.coefficients, scale, |place, sample| {
                // Movies of both games are louder than 16 bits in places. The original cuts that off here, before the blocks
                // go over into each other (0x3001aa20).
                block[place * channels + channel] = sample.clamp(-1.0, 1.0);
            });
        }
        let shared = self.end_before.len();
        for (i, (sample, before)) in self.block.iter_mut().zip(&self.end_before).enumerate() {
            // The channels take turns in this count, so the second is always one step ahead of the first.
            let weight = i as f32 / shared as f32;
            *sample = before + (*sample - before) * weight;
        }
    }

    /// Reads the coefficients of a block for one channel (0x3001ab00).
    fn read_coefficients(&mut self, bits: &mut Bits<'_>) {
        let (first, rest) = self.coefficients.split_at_mut(2);
        first.fill_with(|| read_float(bits));
        let mut volumes = [0.0; BANDS.len()];
        let count = self.bands.len() - 1;
        for volume in &mut volumes[..count] {
            *volume = VOLUMES[bits.read(8) as usize % 256];
        }
        // The band that comes next, and the volume of the one before it.
        let (mut band, mut volume) = (0, 0.0);
        let mut at = 2;
        while at < self.size {
            let groups = if bits.flag() { GROUP_RUNS[bits.read(4) as usize % 16] } else { 1 };
            let end = (at + GROUP * groups).min(self.size);
            let width = bits.read(4);
            let coefficients = &mut rest[at - 2..end - 2];
            if width == 0 {
                coefficients.fill(0.0);
                while self.bands[band] < end {
                    volume = volumes[band];
                    band += 1;
                }
            } else {
                for (at, coefficient) in (at..).zip(coefficients) {
                    if at == self.bands[band] {
                        volume = volumes[band];
                        band += 1;
                    }
                    let steps = bits.read(width);
                    let size = steps as f32 * volume;
                    *coefficient = if steps != 0 && bits.flag() { -size } else { size };
                }
            }
            at = end;
        }
    }
}

/// A number with 5 bits of exponent, 23 of the mantissa and a sign.
fn read_float(bits: &mut Bits<'_>) -> f32 {
    let exponent = bits.read(5) as i32;
    let size = bits.read(23) as f32 * 2_f32.powi(exponent - 23);
    if bits.flag() { -size } else { size }
}

fn error(offset: usize, problem: &'static str) -> MovieError {
    FormatError { format: "BIK sound", offset, problem: problem.into() }.into()
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::testing::{BitWriter, noise};

    /// Writes one of the two coefficients in front.
    fn write_float(stream: &mut BitWriter, value: f64) {
        let exponent = value.abs().log2().floor() + 1.0;
        stream.put(exponent as u32, 5);
        stream.put((value.abs() * 2_f64.powf(23.0 - exponent)) as u32, 23);
        stream.put((value < 0.0).into(), 1);
    }

    /// Writes a block of coefficients without a pattern for one channel. Returns them.
    fn write_channel(
        stream: &mut BitWriter,
        track: &AudioTrack,
        size: usize,
        random: &mut impl FnMut(u32) -> u32,
    ) -> Vec<f64> {
        let mut coefficients: Vec<f64> = (0..2).map(|_| f64::from(random(30_000)) + 1.5).collect();
        coefficients.iter().for_each(|coefficient| write_float(stream, *coefficient));
        let highest = track.rate.div_ceil(2);
        let bands: Vec<u32> = BANDS.into_iter().filter(|hertz| *hertz < highest).collect();
        let steps: Vec<u32> = bands.iter().map(|_| random(30)).collect();
        steps.iter().for_each(|step| stream.put(*step, 8));
        while coefficients.len() < size {
            let run = random(16);
            let is_run = random(2);
            stream.put(is_run, 1);
            if is_run == 1 {
                stream.put(run, 4);
            }
            let groups = if is_run == 1 { GROUP_RUNS[run as usize] } else { 1 };
            let width = random(6);
            stream.put(width, 4);
            for _ in 0..(8 * groups).min(size - coefficients.len()) {
                // The last band that starts at this coefficient or before.
                let at = coefficients.len() as u32 / 2;
                let starts = bands.iter().map(|hertz| size as u32 / 2 * hertz / highest).map(|start| start.max(1));
                let band = starts.filter(|start| *start <= at).count() - 1;
                let value = if width == 0 { 0 } else { random(1 << width) };
                if width > 0 {
                    stream.put(value, width);
                }
                let sign = if value != 0 { random(2) } else { 0 };
                if value != 0 {
                    stream.put(sign, 1);
                }
                let value = f64::from(value) * 10_f64.powf(f64::from(steps[band]) * 0.0664);
                coefficients.push(if sign == 1 { -value } else { value });
            }
        }
        coefficients
    }

    #[test]
    fn sound_is_the_sum_of_its_waves_and_goes_over_from_block_to_block() {
        let mut random = noise(5);
        for (rate, size, channels) in [(11025, 512, 1), (32000, 1024, 2), (44100, 2048, 1), (48000, 2048, 2)] {
            let track = AudioTrack { id: 0, rate, channels };
            let mut decoder = AudioDecoder::new(&track);
            let mut samples = Vec::new();
            // Two packets, of two blocks and of one that is only used in part.
            let mut blocks: Vec<Vec<Vec<f64>>> = Vec::new();
            let (whole, shared) = (size - size / 16, size / 16);
            for lengths in [&[whole, whole][..], &[333]] {
                let mut stream = BitWriter::default();
                for _ in lengths {
                    stream.put(random(4), 2);
                    blocks.push((0..channels).map(|_| write_channel(&mut stream, &track, size, &mut random)).collect());
                    stream.end_word();
                }
                let packet = AudioPacket { samples: lengths.iter().sum(), blocks: &stream.bytes };
                decoder.decode(&packet, &mut samples).expect("a whole packet");
            }
            assert_eq!(samples.len(), 2 * whole + 333);
            assert!(channels == 2 || samples.iter().all(|[left, right]| left == right));

            let wave = |block: usize, channel: usize, at: usize| -> f64 {
                let coefficients = blocks[block][channel].iter().enumerate();
                let sum: f64 =
                    coefficients.map(|(j, x)| x * (PI * j as f64 * (at as f64 + 0.5) / size as f64).cos()).sum();
                sum * 2.0 / (size as f64).sqrt() / 32768.0
            };
            let near_seams = (0..3).flat_map(|block| (0..shared + 4).map(move |at| block * whole + at));
            for at in near_seams.step_by(5).chain((0..2 * whole + 333).step_by(97)) {
                for (channel, sample) in samples[at][..channels].iter().enumerate() {
                    let (block, place) = (at / whole, at % whole);
                    let mut expected = wave(block, channel, place);
                    if block > 0 && place < shared {
                        let weight = (place * channels + channel) as f64 / (shared * channels) as f64;
                        expected = expected * weight + wave(block - 1, channel, whole + place) * (1.0 - weight);
                    }
                    let sample = f64::from(*sample);
                    let error = (sample - expected).abs();
                    assert!(error < 2e-6, "{track:?}, sample {at} of channel {channel}: {sample} is not {expected}");
                }
            }
        }
    }

    #[test]
    fn what_is_louder_than_16_bits_is_cut_off_before_the_blocks_meet() {
        let track = AudioTrack { id: 0, rate: 11025, channels: 1 };
        // A steady level of 3 and then silence: the first coefficient alone gives the same value everywhere.
        let mut stream = BitWriter::default();
        stream.put(0, 2);
        write_float(&mut stream, 3.0 * 32768.0 * 512_f64.sqrt() / 2.0);
        stream.end_word();
        stream.bytes.resize(200, 0);
        stream.bytes.resize(400, 0);
        let mut samples = Vec::new();
        let packet = AudioPacket { samples: 960, blocks: &stream.bytes };
        AudioDecoder::new(&track).decode(&packet, &mut samples).expect("a whole packet");
        assert!(samples[..480].iter().all(|sample| *sample == [1.0; 2]));
        assert_eq!(samples[480 + 8], [0.75; 2], "a quarter of the way from 1 to 0");
        assert!(samples[512..].iter().all(|sample| *sample == [0.0; 2]));
    }

    #[test]
    fn a_new_start_does_not_go_over_from_what_was_before() {
        let track = AudioTrack { id: 0, rate: 11025, channels: 1 };
        let mut random = noise(6);
        let mut packets = [(); 2].map(|()| {
            let mut stream = BitWriter::default();
            stream.put(0, 2);
            write_channel(&mut stream, &track, 512, &mut random);
            stream.bytes
        });
        let mut decoder = AudioDecoder::new(&track);
        let mut decode = |bytes: &[u8], restart| {
            if restart {
                decoder.restart();
            }
            let mut samples = Vec::new();
            decoder.decode(&AudioPacket { samples: 480, blocks: bytes }, &mut samples).map(|()| samples)
        };
        let alone = decode(&packets[1], true).expect("a whole packet");
        decode(&packets[0], false).expect("a whole packet");
        let after_another = decode(&packets[1], false).expect("a whole packet");
        assert_ne!(after_another[..32], alone[..32]);
        assert_eq!(after_another[32..], alone[32..]);
        assert_eq!(decode(&packets[1], true).expect("a whole packet"), alone);

        packets[0].truncate(60);
        let error = decode(&packets[0], true).expect_err("the block is cut off");
        assert_eq!(error.to_string(), "BIK sound, byte 60: the sound is cut off");
    }

    /// Any bits are sound, if there are enough of them.
    #[test]
    fn noise_does_no_harm() {
        let mut random = noise(9);
        for case in 0..300 {
            let track = AudioTrack { id: 0, rate: [11025, 32000, 48000][case % 3], channels: 1 + case % 2 };
            let bytes = Vec::from_iter((0..random(20_000)).map(|_| random(256) as u8));
            let mut samples = Vec::new();
            let packet = AudioPacket { samples: random(1 << 30) as usize, blocks: &bytes };
            assert!(AudioDecoder::new(&track).decode(&packet, &mut samples).is_err(), "{} bytes", bytes.len());
            assert!(samples.len() < bytes.len() * 100);
        }
    }
}
