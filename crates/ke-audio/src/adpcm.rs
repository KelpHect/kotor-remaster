use crate::file::Channels;

/// How far each code moves the place in `STEPS`. The highest bit of a code is its sign and doesn't count.
const MOVES: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];

/// The bytes of one channel that follow each other: the header of a block, or eight codes.
const RUN: usize = 4;

/// How many frames a block of this many bytes holds: one in the header and two for each byte of a channel after it. Codes
/// come in runs of eight, so a block that is cut off within a run loses it.
pub(crate) fn frames(bytes: usize, channels: Channels) -> usize {
    match bytes / (RUN * channels.count()) {
        0 | 1 => 0,
        runs => 1 + (runs - 1) * 2 * RUN,
    }
}

/// Adds the frames of one block to `out`.
pub(crate) fn decode(block: &[u8], channels: Channels, out: &mut Vec<[f32; 2]>) {
    let first = out.len();
    out.resize(first + frames(block.len(), channels), [0.0; 2]);
    let out = &mut out[first..];
    let count = channels.count();
    for channel in 0..count {
        let mut runs = block.as_chunks::<RUN>().0.iter().skip(channel).step_by(count);
        let mut samples = out.iter_mut().map(|frame| &mut frame[channel]);
        let (Some(&[low, high, place, _]), Some(sample)) = (runs.next(), samples.next()) else { return };
        let mut state = State { value: i16::from_le_bytes([low, high]).into(), place: place.min(88).into() };
        *sample = state.sample();
        for code in runs.flatten().flat_map(|byte| [byte & 15, byte >> 4]) {
            let Some(sample) = samples.next() else { break };
            state.advance(code);
            *sample = state.sample();
        }
    }
    if channels == Channels::Mono {
        for frame in out {
            frame[1] = frame[0];
        }
    }
}

struct State {
    value: i32,
    /// Into `STEPS`.
    place: i32,
}

impl State {
    fn sample(&self) -> f32 {
        self.value as f32 / 32768.0
    }

    fn advance(&mut self, code: u8) {
        let step = STEPS[self.place as usize];
        let mut change = step >> 3;
        for (bit, part) in [(4, step), (2, step >> 1), (1, step >> 2)] {
            if code & bit != 0 {
                change += part;
            }
        }
        let change = if code & 8 != 0 { -change } else { change };
        self.value = (self.value + change).clamp(i16::MIN.into(), i16::MAX.into());
        self.place = (self.place + MOVES[usize::from(code & 7)]).clamp(0, 88);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole_numbers(block: &[u8], channels: Channels) -> Vec<[i32; 2]> {
        let mut out = Vec::new();
        decode(block, channels, &mut out);
        out.iter().map(|frame| frame.map(|sample| (sample * 32768.0) as i32)).collect()
    }

    #[test]
    fn the_header_is_the_first_sample_and_codes_follow_low_half_first() {
        // From 100 at step 7: code 7 adds 7/8 + 7/4 + 7/2 + 7 and moves eight places to step 16; code 8 takes 16/8 away.
        let decoded = whole_numbers(&[100, 0, 0, 0, 0x87, 0, 0, 0], Channels::Mono);
        assert_eq!(decoded[..3], [[100, 100], [111, 111], [109, 109]]);
        assert_eq!(decoded.len(), 9);
    }

    #[test]
    fn channels_take_turns_of_eight_codes() {
        let mut block = vec![10, 0, 0, 0, 20, 0, 0, 0];
        block.extend([0x44; 4]); // left rises by a step and an eighth each time
        block.extend([0xcc; 4]); // right falls by as much
        let decoded = whole_numbers(&block, Channels::Stereo);
        assert_eq!(decoded.len(), 9);
        assert_eq!(decoded[..3], [[10, 20], [17, 13], [27, 3]]);
        assert!(decoded.iter().all(|[left, right]| left - 10 == 20 - right));
    }

    #[test]
    fn a_damaged_header_and_the_ends_of_the_range_hold() {
        let mut block = vec![0xff, 0x7f, 255, 0];
        block.extend([0x77; 60]);
        assert!(whole_numbers(&block, Channels::Mono).iter().all(|frame| frame[0] == 32767));
        assert!(whole_numbers(&[1, 2, 3], Channels::Stereo).is_empty());
    }

    #[test]
    fn blocks_of_the_games_hold_2041_frames() {
        assert_eq!((frames(2048, Channels::Stereo), frames(1024, Channels::Mono)), (2041, 2041));
    }
}
