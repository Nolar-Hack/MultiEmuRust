//! Sortie son : file d'attente tenue autour de la latence choisie en ajustant
//! très légèrement la vitesse de lecture (moins de 0,5 %, inaudible).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use emu_core::{Settings, audio::Resampler};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

type Queue = Arc<Mutex<VecDeque<[f32; 2]>>>;

pub struct Audio {
    _stream: cpal::Stream,
    queue: Queue,
    /// Le périphérique a disparu (casque débranché...) : à rouvrir.
    lost: Arc<AtomicBool>,
    rate: f64,
    resampler: Option<(f64, Resampler)>,
    low: [f32; 2],
}

/// Traitement choisi par l'utilisateur.
pub struct Mix {
    /// Volume de chaque côté.
    pub gain: [f32; 2],
    pub mono: bool,
    /// 0 : aucun adoucissement des aigus ; proche de 1 : maximal.
    pub soften: f32,
    pub latency_ms: i64,
}

impl Mix {
    pub fn new(s: &Settings, fast: bool) -> Self {
        let off = s.bool("audio.mute") || fast && s.bool("audio.fast_mute");
        let v = if off { 0.0 } else { s.int("audio.volume") as f32 / 100.0 };
        let b = s.int("audio.balance") as f32 / 100.0;
        Self {
            gain: [v * (1.0 - b.max(0.0)), v * (1.0 + b.min(0.0))],
            mono: s.bool("audio.mono"),
            soften: s.int("audio.lowpass") as f32 * 0.0092,
            latency_ms: s.int("audio.latency"),
        }
    }

    fn apply(&self, mut s: [f32; 2], low: &mut [f32; 2]) -> [f32; 2] {
        if self.mono {
            s = [(s[0] + s[1]) / 2.0; 2];
        }
        std::array::from_fn(|i| {
            low[i] = s[i] + (low[i] - s[i]) * self.soften;
            (low[i] * self.gain[i]).clamp(-1.0, 1.0)
        })
    }
}

impl Audio {
    pub fn open() -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("aucune sortie son")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        let config = supported.config();
        let (rate, channels) = (config.sample_rate as f64, config.channels as usize);
        let queue: Queue = Default::default();
        let lost = Arc::new(AtomicBool::new(false));
        let (q, l) = (queue.clone(), lost.clone());
        let mut last = [0f32; 2];
        let stream = device
            .build_output_stream(
                config,
                move |out: &mut [f32], _| {
                    let mut q = q.lock().unwrap_or_else(|e| e.into_inner());
                    for f in out.chunks_mut(channels) {
                        // File vide : on glisse vers le silence, sans claquement.
                        last = q.pop_front().unwrap_or(last.map(|v| v * 0.995));
                        match f {
                            [m] => *m = (last[0] + last[1]) / 2.0,
                            [a, b, rest @ ..] => {
                                (*a, *b) = (last[0], last[1]);
                                rest.fill(0.0);
                            }
                            [] => {}
                        }
                    }
                },
                move |_| l.store(true, Ordering::Relaxed),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { _stream: stream, queue, lost, rate, resampler: None, low: [0.0; 2] })
    }

    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// `speed` : vitesse de l'émulation, pour garder un son continu en accéléré.
    pub fn push(&mut self, input: &[[f32; 2]], in_rate: f64, mix: &Mix, speed: f64) {
        if self.resampler.as_ref().is_none_or(|r| r.0 != in_rate) {
            self.resampler = Some((in_rate, Resampler::new(in_rate, self.rate)));
        }
        let target = self.rate * mix.latency_ms as f64 / 1000.0;
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        let drift = ((q.len() as f64 - target) / target).clamp(-1.0, 1.0) * 0.005;
        if let Some((_, r)) = &mut self.resampler {
            let low = &mut self.low;
            r.process(input, speed * (1.0 + drift), |s| q.push_back(mix.apply(s, low)));
        }
        let max = (target * 3.0) as usize;
        if q.len() > max {
            let extra = q.len() - target as usize;
            q.drain(..extra);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emu_core::Value;

    fn mix(list: &[(&str, Value)], fast: bool) -> Mix {
        let mut s = Settings(crate::options::OPTIONS.iter().map(|d| (d.key.to_string(), d.default())).collect());
        list.iter().for_each(|(k, v)| { s.0.insert(k.to_string(), v.clone()); });
        Mix::new(&s, fast)
    }

    #[test]
    fn each_setting_does_its_job() {
        let play = |m: &Mix, s| m.apply(s, &mut [0.0; 2]);
        let s = [0.5, -0.25];
        assert_eq!(play(&mix(&[], false), s), s);
        assert_eq!(play(&mix(&[("audio.mono", Value::Bool(true))], false), s), [0.125; 2]);
        assert_eq!(play(&mix(&[("audio.balance", Value::Int(-100))], false), s), [0.5, 0.0]);
        assert_eq!(play(&mix(&[("audio.balance", Value::Int(50))], false), s), [0.25, -0.25]);
        assert_eq!(play(&mix(&[("audio.volume", Value::Int(200))], false), [0.9, 0.1]), [1.0, 0.2]);
        let m = [("audio.fast_mute", Value::Bool(true))];
        assert_eq!((play(&mix(&m, true), s), play(&mix(&m, false), s)), ([0.0, -0.0], s));
    }

    #[test]
    fn softening_keeps_bass_and_removes_treble() {
        let m = mix(&[("audio.lowpass", Value::Int(100))], false);
        let level = |half: usize| {
            let mut low = [0.0; 2];
            (0..48000).map(|n| m.apply([if n / half % 2 == 0 { 0.5 } else { -0.5 }; 2], &mut low)[0].abs()).skip(24000).fold(0.0, f32::max)
        };
        // 24 Hz passe, 12 kHz disparaît presque.
        assert!(level(1000) > 0.45 && level(2) < 0.05, "{} {}", level(1000), level(2));
    }
}
