// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Each pulse receives elapsed seconds t and progress x in [0, 1].
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub(super) enum Pulse {
    Rise,
    Fall,
    Tail,
}
use Pulse::*;

// Integrated pitch glide. The final frequency rings out without a phase jump.
fn glide(t: f64, start: f64, end: f64, bend: f64) -> f64 {
    TAU * (end * t + (start - end) * bend * (1. - (-t / bend).exp()))
}

fn smooth(x: f64) -> f64 {
    x * x * (3. - 2. * x)
}

// Two resonant surfaces with a brief contact sound.
pub(super) fn glass(pulse: Pulse, t: f64, x: f64) -> f64 {
    let (start, end, bend, decay) = match pulse {
        Rise => (872., 1195., 0.0062, 0.109),
        Fall => (991., 889., 0.0059, 0.053),
        Tail => (763., 638., 0.0062, 0.069),
    };
    let phase = glide(t, start, end, bend);
    let mode = |hz: f64, life: f64| (TAU * hz * t).sin() * (-t / life).exp();
    let body = (phase.sin() + 0.19 * (phase * 1.004).sin()) * (-t / decay).exp();
    let rim = 0.47 * mode(2.045 * end, 0.072)
        + 0.25 * mode(3.04 * end, 0.048)
        + 0.17 * mode(4.602 * end, 0.02)
        + 0.10 * mode(6.6 * end, 0.008);
    let tap = 0.22 * (mode(3540., 0.0032) + mode(4900., 0.0025));
    let edge = (t / 0.0019).min((1. - x) / 0.27).min(1.);
    (body + rim + tap) * smooth(edge)
}

// Electronic chirp with bright harmonics that fade before the main tone.
pub(super) fn spark(pulse: Pulse, t: f64, x: f64) -> f64 {
    let (start, end, bend) = match pulse {
        Rise => (605., 1160., 0.048),
        Fall => (1040., 745., 0.022),
        Tail => (790., 465., 0.031),
    };
    let phase = glide(t, start, end, bend);
    let shimmer = (-t / 0.067).exp();
    let air = (-t / 0.013).exp();
    let sound = phase.sin()
        + (0.14 + 0.18 * shimmer) * (phase * 2. + 0.7).sin()
        + (0.09 + 0.15 * shimmer) * (phase * 3. + 2.1).sin()
        + 0.19 * shimmer * (phase * 4. + 1.1).sin()
        + 0.11 * shimmer * (phase * 5. + 0.1).sin()
        + 0.13 * air * ((phase * 6.02).sin() + (phase * 7.15).sin());
    let attack = (t / 0.0024).min(1.);
    let fade = ((1. - x) / 0.43).min(1.);
    sound * smooth(attack) * smooth(fade) * (-1.35 * x).exp()
}

// Brief housing resonances and a second contact as the switch seats.
pub(super) fn switch(pulse: Pulse, t: f64, x: f64) -> f64 {
    let (start, end, bend, decay, scale) = match pulse {
        Rise => (706., 1460., 0.011, 0.030, 1.05),
        Fall => (1270., 910., 0.008, 0.018, 1.),
        Tail => (990., 560., 0.009, 0.023, 0.87),
    };
    let phase = glide(t, start, end, bend);
    let body = (phase.sin()
        + 0.30 * (2. * phase).sin() * (-t / 0.018).exp()
        + 0.14 * (3. * phase).sin() * (-t / 0.011).exp())
        * (-t / decay).exp();
    let a = TAU * scale * t;
    let click = (0.36 * (2460. * a).sin()
        + 0.29 * (3480. * a).sin()
        + 0.22 * (4130. * a).sin()
        + 0.17 * (5310. * a).sin())
        * (-t / 0.0062).exp();
    let thud = 0.64 * glide(t, 507. * scale, 362. * scale, 0.005).sin() * (-t / 0.007).exp();
    let q = (t - 0.0118).max(0.);
    let b = TAU * scale * q;
    let latch = (1. - (-q / 0.00021).exp())
        * (-q / 0.0057).exp()
        * (0.65 * (1870. * b).sin() + 0.45 * (3690. * b).sin() + 0.24 * (4810. * b).sin());
    let edge = (1. - (-t / 0.00028).exp()) * (0.5 - 0.5 * (PI * ((1. - x) * 4.).min(1.)).cos());
    edge * (0.61 * body + 1.10 * click + thud + 1.07 * latch)
}

// Rounded pop with a short, higher rim.
pub(super) fn droplet(pulse: Pulse, t: f64, x: f64) -> f64 {
    let (start, end, bend, rim_hz) = match pulse {
        Rise => (475., 1385., 0.056, 2290.),
        Fall => (1160., 660., 0.032, 1960.),
        Tail => (905., 415., 0.032, 1960.),
    };
    let phase = glide(t, start, end, bend);
    let rim = TAU * (rim_hz * t + 4.5 * (1. - (-150. * t).exp()));
    let edge = (t / 0.0018).min(1.) * ((1. - x) / 0.22).min(1.);
    let body = phase.sin() + 0.28 * (-38. * t).exp() * (2. * phase + 0.25).sin();
    let shine = (phase * 3.08 - 0.6).sin() + 0.55 * (phase * 4.1 + 0.9).sin();
    let bubble = 0.8 * rim.sin() + 0.43 * (rim * 1.56 + 0.4).sin() + 0.25 * (rim * 2.12).sin();
    smooth(edge)
        * (body * (-2.65 * x).exp() + 0.24 * shine * (-54. * t).exp() + bubble * (-116. * t).exp())
}

// Preserve the original 0.9.1 sweep and its exact f32 sample rounding.
pub(super) fn original(pulse: Pulse, t: f64, x: f64) -> f64 {
    use std::f32::consts::TAU;
    let (from, to) = match pulse {
        Rise => (530., 1080.),
        Fall => (660., 440.),
        Tail => (450., 285.),
    };
    let (t, x) = (t as f32, x as f32);
    let phase = TAU * t * (from + (to - from) * x * (1. - x / 3.));
    let tone = phase.sin() + 0.12 * (phase * 2.).sin();
    let edge = (t / 0.006).min((1. - x) / 0.45).min(1.);
    let envelope = edge * edge * (3. - 2. * edge) * (1. - 0.60 * x);
    f64::from((tone * envelope * 5600.).trunc())
}
