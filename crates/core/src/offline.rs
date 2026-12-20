use crate::voice_api::SAMPLE_RATE;

pub mod whisper;

const FRAMES_PER_SECOND: usize = 25;
const FRAME: usize = SAMPLE_RATE as usize / FRAMES_PER_SECOND;
const HISTORY: usize = 15 * FRAMES_PER_SECOND;
const QUIET: usize = 14;
pub const WINDOW: usize = (HISTORY + FRAMES_PER_SECOND) * FRAME;

pub fn speech_break(pcm: &[i16]) -> Option<usize> {
    if pcm.len() != WINDOW {
        return None;
    }
    let mut energy = [0.0; HISTORY + FRAMES_PER_SECOND];
    for (out, frame) in energy.iter_mut().zip(pcm.as_chunks::<FRAME>().0) {
        let (sum, squares) = frame.iter().fold((0i64, 0i64), |(sum, squares), &s| {
            let value = i64::from(s);
            (sum + value, squares + value * value)
        });
        let variance = squares * FRAME as i64 - sum * sum;
        *out = (variance as f32).sqrt() / (FRAME as f32 * 32768.0);
    }
    for end in (HISTORY..energy.len()).step_by(FRAMES_PER_SECOND / 5) {
        let tail = &energy[end + 1 - QUIET..=end];
        if tail.iter().any(|&v| v > 0.012) {
            continue;
        }
        let mut recent = [0.0; HISTORY + 1];
        recent.copy_from_slice(&energy[end - HISTORY..=end]);
        recent.sort_unstable_by(f32::total_cmp);
        let voice = recent[recent.len() * 9 / 10];
        let floor = recent[recent.len() / 10];
        let threshold = (voice * 0.16).min(floor * 1.6 + 0.0004);
        if voice > 0.005 && tail.iter().all(|&v| v <= threshold) {
            return Some((end + 1 - QUIET / 2) * FRAME);
        }
    }
    None
}

pub fn hints(text: &str) -> Result<Vec<String>, &'static str> {
    let mut terms = Vec::<String>::new();
    let mut size = 0;
    for raw in text.split([',', '\n']) {
        let term = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if term.is_empty()
            || terms
                .iter()
                .any(|s| s.to_lowercase() == term.to_lowercase())
        {
            continue;
        }
        if !term.contains(char::is_alphanumeric)
            || term.chars().any(|c| c.is_control() || c.len_utf16() != 1)
        {
            return Err("Use words or names without emoji or control characters");
        }
        size += term.len() + 2;
        if size > 200 {
            return Err("Shorten the list to fit the offline prompt (200 UTF-8 bytes)");
        }
        terms.push(term);
    }
    Ok(terms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_keep_first_spelling_and_order_without_consuming_the_prompt_twice() {
        let list = hints("  Hyvel, New  York\n   \r\n   HYVEL , Яндекс,José, JOSÉ, C++").unwrap();
        assert_eq!(list, ["Hyvel", "New York", "Яндекс", "José", "C++"]);
        assert!(hints(" \n,,\r\n").unwrap().is_empty());
        assert!(hints("word\0").is_err());
        assert!(hints("…").is_err());
        assert!(hints(&"話".repeat(66)).is_ok());
        assert!(hints(&"話".repeat(67)).is_err());
    }

    fn pcm(level: i16) -> Vec<i16> {
        (0..WINDOW)
            .map(|i| if i % 2 == 0 { 900 + level } else { 900 - level })
            .collect()
    }

    #[test]
    fn a_section_finishes_inside_a_pause_with_voice_on_the_near_side() {
        let mut audio = pcm(2000);
        let start = HISTORY - QUIET + 1;
        audio[start * FRAME..(start + QUIET) * FRAME].fill(900);
        assert_eq!(speech_break(&audio), Some((start + QUIET / 2) * FRAME));
        audio[start * FRAME..(start + 1) * FRAME].copy_from_slice(&pcm(2000)[..FRAME]);
        assert_eq!(speech_break(&audio), None);
    }

    #[test]
    fn no_fixed_time_cuts_in_speech_quiet_noise_or_dc_offset() {
        for level in [0, 10, 350, 2400, 30000] {
            let audio = pcm(level);
            assert_eq!(speech_break(&audio), None);
            assert_eq!(speech_break(&audio[FRAME..]), None);
        }
    }
}
