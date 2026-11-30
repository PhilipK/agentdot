//! Critter voices. Who it is decides the sound, so a project is known by ear: animals call, the
//! classic species are synthesized. The alert decides the melody, the same for all of them.
//! Accessories have no say.

use crate::animals::Animal;
use crate::critters::{Base, Species, Topper};
use crate::state::Alert;
use std::f32::consts::TAU;

const RATE: u32 = 44_100;
const SR: f32 = RATE as f32;

/// Whose voice a sound is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Voice {
    Animal(Animal),
    Species(Species),
}

impl Voice {
    /// Tells voices apart in file names.
    pub fn name(self) -> String {
        match self {
            Voice::Animal(a) => format!("animal-{}", a.name()),
            Voice::Species(s) => s.name().to_string(),
        }
    }
}

/// One note: semitones from the voice's pitch, seconds it sounds, seconds until the next one.
type Note = (f32, f32, f32);

fn melody(alert: Alert) -> &'static [Note] {
    match alert {
        // Falls and settles.
        Alert::Done => &[(7.0, 0.16, 0.17), (0.0, 0.34, 0.34)],
        // Rises twice, asking.
        Alert::NeedsInput => &[(0.0, 0.09, 0.10), (7.0, 0.16, 0.26), (0.0, 0.09, 0.10), (7.0, 0.20, 0.20)],
        // Three low thuds.
        Alert::Failed => &[(-5.0, 0.11, 0.19), (-5.0, 0.11, 0.19), (-5.0, 0.18, 0.18)],
    }
}

/// The same tunes for calls, which take longer to recognize than a tone.
fn tune(alert: Alert) -> &'static [Note] {
    match alert {
        Alert::Done => &[(5.0, 0.26, 0.28), (0.0, 0.40, 0.40)],
        Alert::NeedsInput => &[(0.0, 0.16, 0.18), (7.0, 0.22, 0.36), (0.0, 0.16, 0.18), (7.0, 0.26, 0.26)],
        Alert::Failed => &[(-5.0, 0.22, 0.27), (-5.0, 0.22, 0.27), (-7.0, 0.36, 0.36)],
    }
}

const CALL_RATE: f32 = 22_050.0;

/// An animal calling once: 16 bit little endian mono at `CALL_RATE`.
fn call(animal: Animal) -> &'static [u8] {
    match animal {
        Animal::Fox => include_bytes!("../assets/voices/fox.pcm"),
        Animal::Frog => include_bytes!("../assets/voices/frog.pcm"),
        Animal::Owl => include_bytes!("../assets/voices/owl.pcm"),
        Animal::Rabbit => include_bytes!("../assets/voices/rabbit.pcm"),
        Animal::Duck => include_bytes!("../assets/voices/duck.pcm"),
        Animal::Bear => include_bytes!("../assets/voices/bear.pcm"),
        Animal::Pig => include_bytes!("../assets/voices/pig.pcm"),
        Animal::Octopus => include_bytes!("../assets/voices/octopus.pcm"),
        Animal::Mouse => include_bytes!("../assets/voices/mouse.pcm"),
        Animal::Crab => include_bytes!("../assets/voices/crab.pcm"),
        Animal::Hedgehog => include_bytes!("../assets/voices/hedgehog.pcm"),
        Animal::Cat => include_bytes!("../assets/voices/cat.pcm"),
        Animal::Whale => include_bytes!("../assets/voices/whale.pcm"),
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

/// Hz of a melody's 0.
fn pitch(base: Base, topper: Topper) -> f32 {
    let hz = match topper {
        Topper::Bare => 392.0,
        Topper::Ears => 523.0,
        Topper::Bunny => 784.0,
        Topper::Antenna => 622.0,
        Topper::Sprout => 311.0,
        Topper::Horns => 185.0,
    };
    if base == Base::Star { hz * 2.0 } else { hz }
}

/// Harmonics of `hz` at phase `ph`, `amp` by number and frequency, up to where hearing cares.
fn harmonics(ph: f32, hz: f32, amp: impl Fn(f32, f32) -> f32) -> f32 {
    (1..=40).map(|n| n as f32).take_while(|n| n * hz < 9000.0).map(|n| amp(n, n * hz) * (ph * n).sin()).sum()
}

/// A resonance around `center`.
fn formant(hz: f32, center: f32, width: f32) -> f32 {
    (-((hz - center) / width).powi(2)).exp()
}

fn add_note(out: &mut Vec<f32>, at: f32, base: Base, topper: Topper, hz: f32, dur: f32) {
    let tail = match base {
        Base::Star => 0.45,
        Base::Ghost => 0.16,
        Base::Drop => 0.06,
        _ => 0.07,
    };
    let attack = match base {
        Base::Ghost => 0.035,
        Base::Heart => 0.02,
        Base::Wide => 0.012,
        _ => 0.004,
    };
    let start = (at * SR) as usize;
    let len = ((dur + tail) * SR) as usize;
    if out.len() < start + len {
        out.resize(start + len, 0.0);
    }
    let (mut ph, mut breath, mut rng) = (0.0f32, 0.0f32, 1u32);
    for (i, o) in out[start..start + len].iter_mut().enumerate() {
        let x = i as f32 / SR;
        let mut f = hz;
        match topper {
            // Scoops up to the note, as in a mew.
            Topper::Ears => f *= 1.0 - 0.18 * (-x / 0.035).exp(),
            Topper::Antenna => f *= 1.0 + 0.045 * (TAU * 17.0 * x).sin(),
            _ => {}
        }
        match base {
            Base::Ghost => f *= 1.0 + 0.03 * (TAU * 6.5 * x).sin(),
            Base::Drop => f *= 0.75 + 0.9 * (x / 0.07).min(1.0).powi(2),
            _ => {}
        }
        ph += TAU * f / SR;
        let mut v = match base {
            Base::Round => ph.sin() + 0.18 * (2.0 * ph).sin() + 0.25 * (4.0 * ph).sin() * (-x / 0.03).exp(),
            Base::Square => harmonics(ph, f, |n, _| if n % 2.0 == 1.0 { 1.0 / n } else { 0.0 }),
            Base::Wide => harmonics(ph, f, |n, hz| (0.25 + 1.6 * formant(hz, 1100.0, 450.0)) / n.sqrt()),
            Base::Ghost => {
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (rng >> 8) as f32 / 8_388_608.0 - 1.0;
                breath += 0.12 * (noise - breath);
                ph.sin() + 0.12 * (3.0 * ph).sin() + 0.5 * breath
            }
            // A vowel opening up: "aww".
            Base::Heart => {
                let open = (x / 0.14).min(1.0);
                let (a, b) = (500.0 + 300.0 * open, 1000.0 + 350.0 * open);
                harmonics(ph, f, |n, hz| (0.15 + 2.0 * formant(hz, a, 180.0) + 2.0 * formant(hz, b, 220.0)) / n)
            }
            // A bell: partials off the harmonic series, the high ones dying first.
            Base::Star => [(1.0, 1.0, 0.5), (2.76, 0.55, 0.25), (5.4, 0.3, 0.1)]
                .iter()
                .map(|&(ratio, amp, decay): &(f32, f32, f32)| amp * (ph * ratio).sin() * (-x / decay).exp())
                .sum(),
            Base::Drop => ph.sin() + 0.1 * (2.0 * ph).sin(),
        };
        match topper {
            // A growl.
            Topper::Horns => v = (v * 2.2).tanh() * (0.6 + 0.4 * (TAU * 32.0 * x).sin()),
            // Plucked.
            Topper::Sprout => v *= 0.35 + 0.65 * (-x / 0.08).exp(),
            _ => {}
        }
        let decay = match base {
            Base::Round => (-x / 0.22).exp(),
            Base::Drop => (-x / 0.09).exp(),
            Base::Square => (-x / 0.5).exp(),
            _ => 1.0,
        };
        let release = if x > dur { ((dur + tail - x) / tail).max(0.0).powi(2) } else { 1.0 };
        *o += v * (x / attack).min(1.0) * decay * release;
    }
}

/// Samples from -1 to 1, about equally loud for every voice.
fn samples(voice: Voice, alert: Alert) -> Vec<f32> {
    let mut out = Vec::new();
    let mut at = 0.0;
    match voice {
        Voice::Species(species) => {
            let (base, topper) = species.body();
            for &(semitones, dur, step) in melody(alert) {
                add_note(&mut out, at, base, topper, pitch(base, topper) * (semitones / 12.0).exp2(), dur);
                at += step;
            }
        }
        Voice::Animal(animal) => {
            let bytes = call(animal).as_chunks::<2>().0;
            let call: Vec<f32> = bytes.iter().map(|&b| i16::from_le_bytes(b) as f32 / 32768.0).collect();
            for &(semitones, dur, step) in tune(alert) {
                add_call(&mut out, at, &call, semitones, dur);
                at += step;
            }
        }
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

/// The sound `voice` makes for `alert`, as a 16 bit mono WAV file. `volume` from 0 to 1.
pub fn wav(voice: Voice, alert: Alert, volume: f32) -> Vec<u8> {
    let samples = samples(voice, alert);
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

    fn everyone() -> impl Iterator<Item = Voice> {
        Species::all().map(Voice::Species).chain(Animal::ALL.into_iter().map(Voice::Animal))
    }

    #[test]
    fn everyone_sounds_like_itself() {
        let all: std::collections::HashSet<Vec<u8>> = everyone().flat_map(|v| ALERTS.map(|a| wav(v, a, 1.0))).collect();
        assert_eq!(all.len(), everyone().count() * ALERTS.len());
    }

    #[test]
    fn voices_are_short_and_neither_silent_nor_clipped() {
        for voice in everyone() {
            for alert in ALERTS {
                let s = samples(voice, alert);
                let peak = s.iter().fold(0.0f32, |p, v| p.max(v.abs()));
                assert!((0.15..0.91).contains(&peak), "{} {alert:?}: peak {peak}", voice.name());
                assert!(s.iter().all(|v| v.is_finite()));
                assert!((s.len() as f32) < 1.5 * SR, "{} {alert:?}", voice.name());
            }
        }
    }

    #[test]
    fn wav_header_matches_and_volume_scales() {
        let cat = Voice::Species(Species::by_name("cat").unwrap());
        let w = wav(cat, Alert::Done, 1.0);
        let size = |at: usize| u32::from_le_bytes(w[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&w[0..4], &w[8..16], &w[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!((size(4), size(40)), (w.len() - 8, w.len() - 44));
        assert!(wav(cat, Alert::Done, 0.0)[44..].iter().all(|&b| b == 0));
    }

    #[test]
    fn calls_are_higher_when_asking_than_when_failing() {
        // More crossings of zero per second means a higher pitch.
        let pitch = |v: &[f32]| v.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32 / v.len() as f32;
        for animal in Animal::ALL {
            let part = |alert, from: f32, to: f32| {
                let s = samples(Voice::Animal(animal), alert);
                pitch(&s[(from * SR) as usize..((to * SR) as usize).min(s.len())])
            };
            let (asking, failed) = (part(Alert::NeedsInput, 0.18, 0.26), part(Alert::Failed, 0.0, 0.16));
            assert!(asking > failed * 1.2, "{animal:?}: {asking} {failed}");
        }
    }
}
