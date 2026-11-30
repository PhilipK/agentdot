//! Animal voices. The animal decides the sound, so a project is known by ear, and the alert decides
//! the melody, the same for all of them. Accessories have no say.

use crate::cast::Animal;
use crate::session::Alert;
use std::f32::consts::TAU;

const RATE: u32 = 44_100;
const SR: f32 = RATE as f32;

/// One note: semitones from the voice's pitch, seconds it sounds, seconds until the next one.
type Note = (f32, f32, f32);

fn tune(alert: Alert) -> &'static [Note] {
    match alert {
        // Falls and settles.
        Alert::Done => &[(5.0, 0.26, 0.28), (0.0, 0.40, 0.40)],
        // Rises twice, asking.
        Alert::NeedsInput => &[(0.0, 0.16, 0.18), (7.0, 0.22, 0.36), (0.0, 0.16, 0.18), (7.0, 0.26, 0.26)],
        // Three low thuds.
        Alert::Failed => &[(-5.0, 0.22, 0.27), (-5.0, 0.22, 0.27), (-7.0, 0.36, 0.36)],
    }
}

const CALL_RATE: f32 = 22_050.0;

/// An animal calling once: 16 bit little endian mono at `CALL_RATE`.
fn call(animal: Animal) -> &'static [u8] {
    match animal {
        Animal::Fox => include_bytes!("../../assets/voices/fox.pcm"),
        Animal::Frog => include_bytes!("../../assets/voices/frog.pcm"),
        Animal::Owl => include_bytes!("../../assets/voices/owl.pcm"),
        Animal::Rabbit => include_bytes!("../../assets/voices/rabbit.pcm"),
        Animal::Duck => include_bytes!("../../assets/voices/duck.pcm"),
        Animal::Bear => include_bytes!("../../assets/voices/bear.pcm"),
        Animal::Pig => include_bytes!("../../assets/voices/pig.pcm"),
        Animal::Octopus => include_bytes!("../../assets/voices/octopus.pcm"),
        Animal::Mouse => include_bytes!("../../assets/voices/mouse.pcm"),
        Animal::Crab => include_bytes!("../../assets/voices/crab.pcm"),
        Animal::Hedgehog => include_bytes!("../../assets/voices/hedgehog.pcm"),
        Animal::Cat => include_bytes!("../../assets/voices/cat.pcm"),
        Animal::Whale => include_bytes!("../../assets/voices/whale.pcm"),
    }
}

/// Add a call at `at` seconds, `semitones` up and at most `dur` seconds long.
fn add_call(out: &mut Vec<f32>, at: f32, call: &[f32], semitones: f32, dur: f32) {
    const FADE: f32 = 0.04;
    let step = (semitones / 12.0).exp2() * CALL_RATE / SR;
    let len = ((call.len() - 1) as f32 / step).min((dur + FADE) * SR) as usize;
    let start = (at * SR) as usize;
    if out.len() < start + len {
        out.resize(start + len, 0.0);
    }
    for (i, o) in out[start..start + len].iter_mut().enumerate() {
        let x = i as f32 * step;
        let (k, part) = (x as usize, x.fract());
        let next = call.get(k + 1).copied().unwrap_or_default();
        let left = (len - i) as f32 / SR;
        *o += (call[k] + (next - call[k]) * part) * (left / FADE).min(1.0);
    }
}

/// Samples from -1 to 1, about equally loud for every voice.
fn samples(animal: Animal, alert: Alert) -> Vec<f32> {
    let mut out = Vec::new();
    let mut at = 0.0;
    let bytes = call(animal).as_chunks::<2>().0;
    let call: Vec<f32> = bytes.iter().map(|&b| i16::from_le_bytes(b) as f32 / 32768.0).collect();
    for &(semitones, dur, step) in tune(alert) {
        add_call(&mut out, at, &call, semitones, dur);
        at += step;
    }
    // Loudness of the loudest tenth of a second, lows counting less, as to the ear.
    let (mut low, mut loudest) = (0.0f32, 1e-9f32);
    let a = 1.0 - (-TAU * 500.0 / SR).exp();
    let weighted: Vec<f32> = out
        .iter()
        .map(|v| {
            low += a * (v - low);
            v - 0.7 * low
        })
        .collect();
    let tenth = RATE as usize / 10;
    for chunk in weighted.chunks(tenth) {
        loudest = loudest.max((chunk.iter().map(|v| v * v).sum::<f32>() / tenth as f32).sqrt());
    }
    let peak = out.iter().fold(0.0f32, |p, v| p.max(v.abs()));
    let gain = (0.16 / loudest).min(0.9 / peak);
    out.iter_mut().for_each(|v| *v *= gain);
    out
}

/// The sound `animal` makes for `alert`, as a 16 bit mono WAV file. `volume` from 0 to 1.
pub fn wav(animal: Animal, alert: Alert, volume: f32) -> Vec<u8> {
    let samples = samples(animal, alert);
    let size = samples.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + size as usize);
    w.extend(b"RIFF");
    w.extend((36 + size).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes()); // PCM
    w.extend(1u16.to_le_bytes()); // mono
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 2).to_le_bytes()); // bytes per second
    w.extend(2u16.to_le_bytes()); // bytes per frame
    w.extend(16u16.to_le_bytes()); // bits per sample
    w.extend(b"data");
    w.extend(size.to_le_bytes());
    for v in samples {
        w.extend((((v * volume).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALERTS: [Alert; 3] = [Alert::Done, Alert::NeedsInput, Alert::Failed];

    #[test]
    fn everyone_sounds_like_itself() {
        let all: std::collections::HashSet<Vec<u8>> =
            Animal::ALL.into_iter().flat_map(|a| ALERTS.map(|alert| wav(a, alert, 1.0))).collect();
        assert_eq!(all.len(), Animal::ALL.len() * ALERTS.len());
    }

    #[test]
    fn voices_are_short_and_neither_silent_nor_clipped() {
        for animal in Animal::ALL {
            for alert in ALERTS {
                let s = samples(animal, alert);
                let peak = s.iter().fold(0.0f32, |p, v| p.max(v.abs()));
                assert!((0.15..0.91).contains(&peak), "{animal:?} {alert:?}: peak {peak}");
                assert!(s.iter().all(|v| v.is_finite()));
                assert!((s.len() as f32) < 1.5 * SR, "{animal:?} {alert:?}");
            }
        }
    }

    #[test]
    fn wav_header_matches_and_volume_scales() {
        let w = wav(Animal::Cat, Alert::Done, 1.0);
        let size = |at: usize| u32::from_le_bytes(w[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&w[0..4], &w[8..16], &w[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!((size(4), size(40)), (w.len() - 8, w.len() - 44));
        assert!(wav(Animal::Cat, Alert::Done, 0.0)[44..].iter().all(|&b| b == 0));
    }

    #[test]
    fn calls_are_higher_when_asking_than_when_failing() {
        // More crossings of zero per second means a higher pitch.
        let pitch = |v: &[f32]| v.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32 / v.len() as f32;
        for animal in Animal::ALL {
            let part = |alert, from: f32, to: f32| {
                let s = samples(animal, alert);
                pitch(&s[(from * SR) as usize..((to * SR) as usize).min(s.len())])
            };
            let (asking, failed) = (part(Alert::NeedsInput, 0.18, 0.26), part(Alert::Failed, 0.0, 0.16));
            assert!(asking > failed * 1.2, "{animal:?}: {asking} {failed}");
        }
    }
}
