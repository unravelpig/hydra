//! The handheld layout's looks: whole styles after the handhelds of each
//! time. A look has its two tones, the ink everything is written with, how
//! round the corners are, a font and its own sounds.

use std::sync::atomic::{AtomicU32, Ordering};

use hydra_media::wav::Clip;

use crate::big_picture::nav::audio::Cue;

type Rgb = (u8, u8, u8);

/// What a look sounds like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sounds {
    /// Hydra's own.
    Hydra,
    /// Square waves, two notes at most.
    Chip,
    /// Rounder square waves, a little chord.
    Bright,
    /// Small bells.
    Glass,
    /// Dry clicks.
    Click,
    /// A coin-op machine.
    Arcade,
}

pub struct Look {
    pub id: &'static str,
    pub name: &'static str,
    pub accent: Rgb,
    pub background: Rgb,
    /// What stands for white.
    pub ink: Rgb,
    /// How round the corners are: 1 as designed, 0 square.
    pub corners: f32,
    pub pixel_font: bool,
    pub sounds: Sounds,
}

const WHITE: Rgb = (255, 255, 255);

pub const LOOKS: [Look; 8] = [
    Look {
        id: "hydra",
        name: "Hydra",
        accent: (45, 212, 191),
        background: (8, 8, 8),
        ink: WHITE,
        corners: 1.,
        pixel_font: false,
        sounds: Sounds::Hydra,
    },
    Look {
        id: "brick",
        name: "Brick 89",
        accent: (155, 188, 15),
        background: (15, 30, 15),
        ink: (208, 226, 160),
        corners: 0.,
        pixel_font: true,
        sounds: Sounds::Chip,
    },
    Look {
        id: "berry",
        name: "Clear berry 98",
        accent: (255, 122, 172),
        background: (38, 16, 58),
        ink: (247, 236, 255),
        corners: 1.35,
        pixel_font: false,
        sounds: Sounds::Bright,
    },
    Look {
        id: "indigo",
        name: "Indigo 01",
        accent: (255, 196, 72),
        background: (23, 21, 62),
        ink: (236, 238, 255),
        corners: 0.6,
        pixel_font: false,
        sounds: Sounds::Bright,
    },
    Look {
        id: "twin",
        name: "Two screens 04",
        accent: (110, 200, 255),
        background: (40, 44, 51),
        ink: (240, 246, 250),
        corners: 0.3,
        pixel_font: false,
        sounds: Sounds::Click,
    },
    Look {
        id: "wave",
        name: "Wave 05",
        accent: (86, 156, 255),
        background: (3, 10, 34),
        ink: (226, 238, 255),
        corners: 0.45,
        pixel_font: false,
        sounds: Sounds::Glass,
    },
    Look {
        id: "neon",
        name: "Neon 17",
        accent: (255, 84, 72),
        background: (36, 38, 42),
        ink: (224, 251, 255),
        corners: 0.75,
        pixel_font: false,
        sounds: Sounds::Click,
    },
    Look {
        id: "arcade",
        name: "Arcade 84",
        accent: (255, 66, 180),
        background: (11, 4, 24),
        ink: (255, 240, 150),
        corners: 0.,
        pixel_font: true,
        sounds: Sounds::Arcade,
    },
];

pub fn find(id: Option<&str>) -> &'static Look {
    LOOKS
        .iter()
        .find(|look| Some(look.id) == id)
        .unwrap_or(&LOOKS[0])
}

/// The look in use, by its place in [`LOOKS`]: every box and word of a
/// frame asks.
static USED: AtomicU32 = AtomicU32::new(0);

pub fn set_used(look: &'static Look) {
    let index = LOOKS.iter().position(|l| l.id == look.id).unwrap_or(0);
    USED.store(index as u32, Ordering::Relaxed);
}

/// The look in use (Hydra's own out of the handheld layout).
pub fn used() -> &'static Look {
    if !super::known_on() {
        return &LOOKS[0];
    }
    &LOOKS[USED.load(Ordering::Relaxed) as usize % LOOKS.len()]
}

// ---- the sounds -------------------------------------------------------------

const RATE: u32 = 44_100;

#[derive(Clone, Copy)]
enum Wave {
    /// A square wave, high for this part of its period.
    Square(f32),
    Triangle,
    /// A sine with a bell's second partial.
    Bell,
    Noise,
}

struct Note {
    wave: Wave,
    /// From this pitch to this one (Hz).
    pitch: (f32, f32),
    start_ms: f32,
    length_ms: f32,
    volume: f32,
}

const fn note(wave: Wave, pitch: (f32, f32), start_ms: f32, length_ms: f32, volume: f32) -> Note {
    Note {
        wave,
        pitch,
        start_ms,
        length_ms,
        volume,
    }
}

fn notes(sounds: Sounds, cue: Cue) -> Vec<Note> {
    use Wave::*;
    match (sounds, cue) {
        (Sounds::Hydra, _) => Vec::new(),
        (Sounds::Chip, Cue::Scroll) => vec![note(Square(0.5), (880., 880.), 0., 28., 0.35)],
        (Sounds::Chip, Cue::Select) => vec![
            note(Square(0.25), (1046., 1046.), 0., 45., 0.45),
            note(Square(0.25), (1568., 1568.), 45., 90., 0.45),
        ],
        (Sounds::Chip, Cue::Back) => vec![
            note(Square(0.25), (784., 784.), 0., 45., 0.42),
            note(Square(0.25), (523., 523.), 45., 80., 0.42),
        ],
        (Sounds::Chip, Cue::Launch) => vec![
            note(Square(0.5), (1046., 1046.), 0., 90., 0.45),
            note(Square(0.5), (2093., 2093.), 90., 520., 0.45),
        ],
        (Sounds::Bright, Cue::Scroll) => vec![note(Triangle, (1318., 1318.), 0., 34., 0.6)],
        (Sounds::Bright, Cue::Select) => vec![
            note(Triangle, (988., 988.), 0., 60., 0.7),
            note(Triangle, (1480., 1480.), 50., 130., 0.7),
        ],
        (Sounds::Bright, Cue::Back) => vec![
            note(Triangle, (988., 988.), 0., 60., 0.6),
            note(Triangle, (740., 740.), 50., 110., 0.6),
        ],
        (Sounds::Bright, Cue::Launch) => vec![
            note(Triangle, (784., 784.), 0., 130., 0.6),
            note(Triangle, (988., 988.), 100., 130., 0.6),
            note(Triangle, (1175., 1175.), 200., 130., 0.6),
            note(Bell, (1568., 1568.), 300., 620., 0.6),
        ],
        (Sounds::Glass, Cue::Scroll) => vec![note(Bell, (1760., 1760.), 0., 60., 0.32)],
        (Sounds::Glass, Cue::Select) => vec![
            note(Bell, (1174., 1174.), 0., 220., 0.5),
            note(Bell, (1760., 1760.), 40., 260., 0.35),
        ],
        (Sounds::Glass, Cue::Back) => vec![note(Bell, (880., 830.), 0., 200., 0.5)],
        (Sounds::Glass, Cue::Launch) => vec![
            note(Bell, (587., 587.), 0., 900., 0.4),
            note(Bell, (880., 880.), 120., 850., 0.4),
            note(Bell, (1480., 1480.), 260., 800., 0.35),
        ],
        (Sounds::Click, Cue::Scroll) => vec![
            note(Noise, (1., 1.), 0., 6., 0.35),
            note(Triangle, (1900., 1200.), 0., 14., 0.5),
        ],
        (Sounds::Click, Cue::Select) => vec![
            note(Noise, (1., 1.), 0., 8., 0.4),
            note(Triangle, (1200., 1500.), 0., 60., 0.7),
        ],
        (Sounds::Click, Cue::Back) => vec![
            note(Noise, (1., 1.), 0., 8., 0.4),
            note(Triangle, (900., 620.), 0., 60., 0.7),
        ],
        (Sounds::Click, Cue::Launch) => vec![
            note(Noise, (1., 1.), 0., 8., 0.5),
            note(Triangle, (740., 740.), 0., 70., 0.7),
            note(Noise, (1., 1.), 110., 8., 0.5),
            note(Triangle, (1480., 1480.), 110., 260., 0.7),
        ],
        (Sounds::Arcade, Cue::Scroll) => vec![note(Square(0.5), (440., 660.), 0., 30., 0.35)],
        (Sounds::Arcade, Cue::Select) => vec![
            note(Square(0.5), (988., 988.), 0., 70., 0.42),
            note(Square(0.5), (1319., 1319.), 70., 240., 0.42),
        ],
        (Sounds::Arcade, Cue::Back) => vec![note(Square(0.5), (700., 180.), 0., 130., 0.4)],
        (Sounds::Arcade, Cue::Launch) => vec![
            note(Square(0.25), (523., 523.), 0., 80., 0.42),
            note(Square(0.25), (659., 659.), 80., 80., 0.42),
            note(Square(0.25), (784., 784.), 160., 80., 0.42),
            note(Square(0.25), (1046., 1046.), 240., 320., 0.42),
        ],
    }
}

/// `cue` as `sounds` plays it; `None` for Hydra's own file.
pub fn clip(sounds: Sounds, cue: Cue) -> Option<Clip> {
    let notes = notes(sounds, cue);
    let end = notes
        .iter()
        .map(|n| n.start_ms + n.length_ms)
        .fold(0f32, f32::max);
    if end <= 0. {
        return None;
    }
    let at = |ms: f32| (ms / 1000. * RATE as f32) as usize;
    let mut samples = vec![0f32; at(end) + 1];
    let mut noise: u32 = 0x1234_5678;
    for n in &notes {
        let length = at(n.length_ms).max(1);
        let mut phase = 0f32;
        for i in 0..length {
            let t = i as f32 / length as f32;
            phase += (n.pitch.0 + (n.pitch.1 - n.pitch.0) * t) / RATE as f32;
            let turn = phase.fract();
            let angle = phase * std::f32::consts::TAU;
            let value = match n.wave {
                Wave::Square(high) => {
                    if turn < high {
                        1.
                    } else {
                        -1.
                    }
                }
                Wave::Triangle => 4. * (turn - 0.5).abs() - 1.,
                Wave::Bell => angle.sin() * 0.8 + (angle * 2.76).sin() * 0.2 * (1. - t),
                Wave::Noise => {
                    noise ^= noise << 13;
                    noise ^= noise >> 17;
                    noise ^= noise << 5;
                    noise as f32 / u32::MAX as f32 * 2. - 1.
                }
            };
            // 2 ms in, so it does not click, and down to nothing at the end
            let rise = (i as f32 / (RATE as f32 * 0.002)).min(1.);
            let fall = (1. - t) * (1. - t);
            if let Some(sample) = samples.get_mut(at(n.start_ms) + i) {
                *sample += value * n.volume * rise * fall;
            }
        }
    }
    for sample in &mut samples {
        *sample = sample.clamp(-1., 1.);
    }
    Some(Clip {
        rate: RATE,
        channels: 1,
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_sounds_and_reads() {
        let light = |(r, g, b): Rgb| {
            let linear = |v: u8| {
                let v = f32::from(v) / 255.;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        };
        for look in &LOOKS {
            // the ink and the accent stand out from the background
            let contrast = |c| (light(c) + 0.05) / (light(look.background) + 0.05);
            assert!(contrast(look.ink) > 7., "{}", look.id);
            assert!(contrast(look.accent) > 3., "{}", look.id);
            // (the background is lightened by adding to it)
            assert!(look.background.0 < 200 && look.background.2 < 200);
            for cue in [Cue::Back, Cue::Launch, Cue::Scroll, Cue::Select] {
                let clip = clip(look.sounds, cue);
                assert_eq!(clip.is_none(), look.sounds == Sounds::Hydra);
                if let Some(clip) = clip {
                    assert!(clip.samples.iter().any(|s| s.abs() > 0.05));
                    assert!(clip.samples.len() < RATE as usize * 5 / 4);
                }
            }
        }
        assert_eq!(find(Some("nothing")).id, "hydra");
    }
}
