use crate::*;

const SR: f64 = 48_000.0;

fn db(kind: FilterType, freq: f64, gain: f64, q: f64, at: f64) -> f64 {
    Coeffs::design(&BandParams::new(kind, freq, gain, q), SR).magnitude_db(at, SR)
}

#[test]
fn peak_has_requested_gain_at_center() {
    for g in [-12.0, -3.0, 6.0, 12.0] {
        let m = db(FilterType::Peak, 1000.0, g, 1.0, 1000.0);
        assert!((m - g).abs() < 0.01, "gain {g} got {m}");
    }
}

#[test]
fn peak_is_flat_far_from_center() {
    assert!(db(FilterType::Peak, 1000.0, 12.0, 4.0, 20.0).abs() < 0.1);
    assert!(db(FilterType::Peak, 1000.0, 12.0, 4.0, 20_000.0).abs() < 0.5);
}

#[test]
fn shelves_reach_full_gain_in_their_band() {
    assert!((db(FilterType::LowShelf, 200.0, 9.0, 0.707, 20.0) - 9.0).abs() < 0.1);
    assert!((db(FilterType::HighShelf, 4000.0, -6.0, 0.707, 20_000.0) + 6.0).abs() < 0.3);
    assert!(db(FilterType::LowShelf, 200.0, 9.0, 0.707, 10_000.0).abs() < 0.1);
}

#[test]
fn shelf_midpoint_is_half_gain() {
    let m = db(FilterType::LowShelf, 200.0, 10.0, 0.707, 200.0);
    assert!((m - 5.0).abs() < 0.1, "got {m}");
}

#[test]
fn lowpass_and_highpass_are_minus_3db_at_cutoff() {
    let q = std::f64::consts::FRAC_1_SQRT_2;
    assert!((db(FilterType::LowPass, 1000.0, 0.0, q, 1000.0) + 3.0103).abs() < 0.01);
    assert!((db(FilterType::HighPass, 1000.0, 0.0, q, 1000.0) + 3.0103).abs() < 0.01);
}

#[test]
fn notch_is_deep_at_center_and_allpass_is_flat() {
    assert!(db(FilterType::Notch, 1000.0, 0.0, 5.0, 1000.0) < -60.0);
    for f in [50.0, 1000.0, 10_000.0] {
        assert!(db(FilterType::AllPass, 1000.0, 0.0, 1.0, f).abs() < 0.001);
    }
}

#[test]
fn disabled_band_is_identity() {
    let mut p = BandParams::new(FilterType::Peak, 1000.0, 12.0, 1.0);
    p.enabled = false;
    assert_eq!(Coeffs::design(&p, SR), Coeffs::IDENTITY);
}

#[test]
fn extreme_params_stay_finite() {
    for kind in [FilterType::Peak, FilterType::LowShelf, FilterType::HighShelf, FilterType::LowPass, FilterType::HighPass] {
        let c = Coeffs::design(&BandParams::new(kind, 1.0e9, 40.0, 0.0, ), SR);
        assert!([c.b0, c.b1, c.b2, c.a1, c.a2].iter().all(|v| v.is_finite()));
        let mut st = BiquadState::default();
        let mut peak = 0f32;
        for i in 0..10_000 {
            let y = st.process(&c, if i == 0 { 1.0 } else { 0.0 });
            peak = peak.max(y.abs());
            assert!(y.is_finite());
        }
        assert!(peak < 1.0e6);
    }
}

#[test]
fn measured_gain_matches_analytic_response() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings {
        bands: vec![BandParams::new(FilterType::Peak, 1000.0, 6.0, 1.0)],
        limiter_ceiling_db: 20.0,
        ..Default::default()
    });
    let n = 48_000;
    let mut l: Vec<f32> = (0..n).map(|i| 0.1 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / SR).sin() as f32).collect();
    let mut r = l.clone();
    chain.process_stereo(&mut l, &mut r);
    let rms = |v: &[f32]| (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
    let gain = 20.0 * (rms(&l[n / 2..]) / (0.1 / 2f64.sqrt())).log10();
    assert!((gain - 6.0).abs() < 0.05, "measured {gain}");
}

#[test]
fn preamp_applies_gain() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { preamp_db: -6.0206, limiter_ceiling_db: 20.0, ..Default::default() });
    let delay = chain.latency_samples() * 2;
    let mut buf = vec![0.5f32; delay + 8];
    chain.process_interleaved(&mut buf);
    assert!(buf[delay..].iter().all(|x| (*x - 0.25).abs() < 1e-4));
}

#[test]
fn balance_attenuates_opposite_channel_only() {
    assert_eq!(balance_gains(0.0), (1.0, 1.0));
    assert_eq!(balance_gains(1.0), (0.0, 1.0));
    assert_eq!(balance_gains(-1.0), (1.0, 0.0));
    assert_eq!(balance_gains(0.5), (0.5, 1.0));
    assert_eq!(balance_gains(9.0), (0.0, 1.0));
}

#[test]
fn limiter_never_exceeds_ceiling_even_for_huge_boost() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings {
        bands: vec![BandParams::new(FilterType::LowShelf, 200.0, 18.0, 0.707)],
        preamp_db: 12.0,
        limiter_ceiling_db: -1.0,
        ..Default::default()
    });
    let ceiling = db_to_lin(-1.0) as f32;
    let mut buf: Vec<f32> = (0..96_000)
        .flat_map(|i| {
            let s = (2.0 * std::f64::consts::PI * 80.0 * (i / 2) as f64 / SR).sin() as f32;
            [s, s]
        })
        .collect();
    chain.process_interleaved(&mut buf);
    let peak = buf.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak <= ceiling + 1e-6, "peak {peak} > {ceiling}");
}

#[test]
fn limiter_is_transparent_below_ceiling_and_survives_nan() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { limiter_ceiling_db: -0.3, ..Default::default() });
    let delay = chain.latency_samples() * 2;
    let mut buf = vec![0.2f32, -0.2, 0.1, 0.1];
    buf.resize(4 + delay, 0.0);
    let orig = buf[..4].to_vec();
    chain.process_interleaved(&mut buf);
    assert_eq!(&buf[delay..delay + 4], &orig[..]);
    let mut bad = vec![f32::NAN, f32::INFINITY, 0.1, 0.1];
    bad.resize(4 + delay, 0.1);
    chain.process_interleaved(&mut bad);
    assert!(bad.iter().all(|x| x.is_finite()));
}

#[test]
fn bypass_is_transparent_and_settings_roundtrip_json() {
    let mut s = EqSettings {
        bands: vec![BandParams::new(FilterType::Peak, 1000.0, 12.0, 1.0)],
        preamp_db: 6.0,
        auto_preamp: false,
        balance: 0.5,
        limiter_ceiling_db: 6.0,
        bypass: true,
        ab_loudness_match: false,
        eq_bypass: false,
        effects_bypass: false,
        effects: vec![],
        solo_band: None,
        correction: None,
        graphic_compensation: false,
        trim_db: 0.0,
    };
    let mut chain = Chain::new(SR);
    chain.apply(&s);
    let delay = chain.latency_samples() * 2;
    let orig = sine_stereo(440.0, 0.3, 0.2, 0.05);
    let mut buf = orig.clone();
    chain.process_interleaved(&mut buf);
    assert_eq!(&buf[delay..], &orig[..orig.len() - delay]);
    s.bypass = false;
    let json = serde_json::to_string(&s).unwrap();
    let back: EqSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(back.bands, s.bands);
    assert_eq!(back.preamp_db, 6.0);
    let partial: EqSettings = serde_json::from_str("{\"preamp_db\": -3.0}").unwrap();
    assert_eq!(partial.preamp_db, -3.0);
    assert!(partial.bands.is_empty());
    assert!(!partial.eq_bypass && !partial.effects_bypass);
}

fn sine_stereo(freq: f64, amp_l: f64, amp_r: f64, secs: f64) -> Vec<f32> {
    let n = (SR * secs) as usize;
    (0..n)
        .flat_map(|i| {
            let s = (2.0 * std::f64::consts::PI * freq * i as f64 / SR).sin();
            [(amp_l * s) as f32, (amp_r * s) as f32]
        })
        .collect()
}

fn tail_rms(buf: &[f32], ch: usize) -> f64 {
    let frames: Vec<f64> = buf.as_chunks::<2>().0.iter().map(|f| f[ch] as f64).collect();
    let tail = &frames[frames.len() / 2..];
    (tail.iter().map(|x| x * x).sum::<f64>() / tail.len() as f64).sqrt()
}

fn goertzel(buf: &[f32], ch: usize, freq: f64) -> f64 {
    let frames: Vec<f64> = buf.as_chunks::<2>().0.iter().map(|f| f[ch] as f64).collect();
    let tail = &frames[frames.len() / 2..];
    let w = 2.0 * std::f64::consts::PI * freq / SR;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, x) in tail.iter().enumerate() {
        re += x * (w * i as f64).cos();
        im += x * (w * i as f64).sin();
    }
    2.0 * (re * re + im * im).sqrt() / tail.len() as f64
}

fn run_effect(spec: EffectSpec, buf: &mut [f32]) {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { effects: vec![spec], limiter_ceiling_db: 20.0, ..Default::default() });
    chain.process_interleaved(buf);
}

#[test]
fn compressor_follows_static_curve() {
    let (thr, ratio) = (-20.0, 4.0);
    let amp = 10f64.powf(-8.0 / 20.0);
    let mut buf = sine_stereo(1000.0, amp, amp, 3.0);
    let in_rms = tail_rms(&buf, 0);
    run_effect(EffectSpec::Compressor(CompressorParams { threshold_db: thr, ratio, ..Default::default() }), &mut buf);
    let g = 20.0 * (tail_rms(&buf, 0) / in_rms).log10();
    let expected = -((-8.0 - thr) * (1.0 - 1.0 / ratio));
    assert!((g - expected).abs() < 0.8, "gain {g} expected {expected}");
}

#[test]
fn compressor_is_transparent_below_threshold_and_adds_makeup() {
    let amp = 10f64.powf(-40.0 / 20.0);
    let mut buf = sine_stereo(1000.0, amp, amp, 2.0);
    let in_rms = tail_rms(&buf, 0);
    run_effect(EffectSpec::Compressor(CompressorParams { threshold_db: -20.0, ..Default::default() }), &mut buf);
    assert!((20.0 * (tail_rms(&buf, 0) / in_rms).log10()).abs() < 0.05);
    let mut buf = sine_stereo(1000.0, amp, amp, 2.0);
    run_effect(EffectSpec::Compressor(CompressorParams { threshold_db: -20.0, makeup_db: 6.0, ..Default::default() }), &mut buf);
    assert!((20.0 * (tail_rms(&buf, 0) / in_rms).log10() - 6.0).abs() < 0.05);
}

#[test]
fn bass_enhancer_adds_harmonics_and_keeps_fundamental() {
    let mut buf = sine_stereo(60.0, 0.3, 0.3, 3.0);
    let (f0, h3) = (goertzel(&buf, 0, 60.0), goertzel(&buf, 0, 180.0));
    assert!(h3 < 1e-3);
    run_effect(EffectSpec::BassEnhancer(BassParams { freq: 80.0, amount: 0.5, ..Default::default() }), &mut buf);
    let (f1, h3b) = (goertzel(&buf, 0, 60.0), goertzel(&buf, 0, 180.0));
    assert!(h3b > 0.01, "3rd harmonic {h3b}");
    assert!((20.0 * (f1 / f0).log10()).abs() < 2.0, "fundamental moved {} dB", 20.0 * (f1 / f0).log10());
}

#[test]
fn bass_enhancer_leaves_high_frequencies_alone() {
    let mut buf = sine_stereo(5000.0, 0.3, 0.3, 1.0);
    let before = tail_rms(&buf, 0);
    run_effect(EffectSpec::BassEnhancer(BassParams { amount: 1.0, ..Default::default() }), &mut buf);
    assert!((20.0 * (tail_rms(&buf, 0) / before).log10()).abs() < 0.1);
}

#[test]
fn crossfeed_leaks_lows_more_than_highs() {
    let mut low = sine_stereo(100.0, 0.5, 0.0, 1.0);
    run_effect(EffectSpec::Crossfeed(CrossfeedParams { level_db: -6.0, cutoff: 700.0, ..Default::default() }), &mut low);
    let leak_low = tail_rms(&low, 1) / tail_rms(&low, 0);
    let g = 10f64.powf(-6.0 / 20.0);
    assert!((leak_low - g).abs() < 0.03, "low leak {leak_low} expected {g}");
    let mut high = sine_stereo(8000.0, 0.5, 0.0, 1.0);
    run_effect(EffectSpec::Crossfeed(CrossfeedParams { level_db: -6.0, cutoff: 700.0, ..Default::default() }), &mut high);
    assert!(tail_rms(&high, 1) / tail_rms(&high, 0) < 0.05);
}

#[test]
fn widener_width_zero_is_mono_and_one_is_identity() {
    let mut buf = sine_stereo(440.0, 0.4, 0.1, 0.5);
    let orig = buf.clone();
    run_effect(EffectSpec::Widener(WidenerParams { width: 1.0, ..Default::default() }), &mut buf);
    let delay = Chain::new(SR).latency_samples() * 2;
    assert!(buf[delay..].iter().zip(&orig[..orig.len() - delay]).all(|(a, b)| (a - b).abs() < 1e-6));
    let mut mono_buf = orig.clone();
    run_effect(EffectSpec::Widener(WidenerParams { width: 0.0, ..Default::default() }), &mut mono_buf);
    assert!(mono_buf.as_chunks::<2>().0.iter().all(|f| (f[0] - f[1]).abs() < 1e-6));
    let mut wide = orig.clone();
    run_effect(EffectSpec::Widener(WidenerParams { width: 2.0, ..Default::default() }), &mut wide);
    let side = |b: &[f32]| b.as_chunks::<2>().0.iter().map(|f| ((f[0] - f[1]) as f64).abs()).sum::<f64>();
    assert!((side(&wide) / side(&orig) - 2.0).abs() < 0.02);
}

#[test]
fn disabled_effects_and_bypass_are_transparent() {
    let orig = sine_stereo(300.0, 0.3, 0.2, 0.3);
    let c = CompressorParams { enabled: false, ..Default::default() };
    let mut buf = orig.clone();
    run_effect(EffectSpec::Compressor(c), &mut buf);
    let delay = Chain::new(SR).latency_samples() * 2;
    assert_eq!(&buf[delay..], &orig[..orig.len() - delay]);
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { effects: vec![EffectSpec::Widener(WidenerParams { width: 0.0, enabled: true, ..Default::default() })], bypass: true, limiter_ceiling_db: 20.0, ..Default::default() });
    let mut buf = orig.clone();
    chain.process_interleaved(&mut buf);
    assert_eq!(&buf[delay..], &orig[..orig.len() - delay]);
}

#[test]
fn effects_json_roundtrip_params_and_sanitize() {
    let s = EqSettings { effects: vec![EffectSpec::Compressor(Default::default()), EffectSpec::Widener(Default::default())], ..Default::default() };
    let back: EqSettings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back.effects, s.effects);
    let from_min: EqSettings = serde_json::from_str(r#"{"effects":[{"kind":"Crossfeed"}]}"#).unwrap();
    assert_eq!(from_min.effects, vec![EffectSpec::Crossfeed(Default::default())]);
    let mut e = EffectSpec::Compressor(Default::default());
    e.set_param(1, 9999.0);
    e.set_param(0, f64::NAN);
    assert_eq!(e.params()[1].value, 20.0);
    assert!(e.sanitized().params()[0].value.is_finite());
}

#[test]
fn effect_updates_keep_state_and_reorder_safely() {
    let mut chain = Chain::new(SR);
    let a = EffectSpec::Compressor(Default::default());
    let b = EffectSpec::Widener(Default::default());
    chain.apply(&EqSettings { effects: vec![a.clone(), b.clone()], ..Default::default() });
    let mut buf = sine_stereo(200.0, 0.5, 0.4, 0.2);
    chain.process_interleaved(&mut buf);
    chain.apply(&EqSettings { effects: vec![b, a], ..Default::default() });
    chain.process_interleaved(&mut buf);
    chain.apply(&EqSettings { effects: vec![], ..Default::default() });
    chain.process_interleaved(&mut buf);
    assert!(buf.iter().all(|x| x.is_finite()));
}

#[test]
fn spectrum_peaks_at_tone_frequency_with_correct_level() {
    for (freq, amp) in [(100.0f64, 0.5f64), (1000.0, 0.25), (8000.0, 0.1)] {
        let mut a = spectrum::Analyzer::new(SR);
        let mono: Vec<f32> = (0..8192).map(|i| (amp * (2.0 * std::f64::consts::PI * freq * i as f64 / SR).sin()) as f32).collect();
        a.push(&mono);
        let bands = a.compute(0.0).to_vec();
        let (best, level) = bands.iter().enumerate().fold((0, f32::MIN), |m, (i, v)| if *v > m.1 { (i, *v) } else { m });
        let center = spectrum::Analyzer::band_center_hz(best);
        assert!((center / freq).log2().abs() < 0.2, "{freq} Hz peaked at band centre {center}");
        let expected = 20.0 * amp.log10();
        assert!((level as f64 - expected).abs() < 2.0, "{freq} Hz level {level} expected {expected}");
    }
}

#[test]
fn spectrum_silence_is_floor_and_release_decays() {
    let mut a = spectrum::Analyzer::new(SR);
    a.push(&vec![0.0; 4096]);
    assert!(a.compute(0.0).iter().all(|v| *v <= -99.0));
    let tone: Vec<f32> = (0..4096).map(|i| (0.5 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / SR).sin()) as f32).collect();
    a.push(&tone);
    let loud = a.compute(0.0).iter().cloned().fold(f32::MIN, f32::max);
    a.push(&vec![0.0; 4096]);
    let after = a.compute(6.0).iter().cloned().fold(f32::MIN, f32::max);
    assert!((loud - after - 6.0).abs() < 0.01, "loud {loud} after {after}");
    a.push(&[f32::NAN, f32::INFINITY]);
    assert!(a.compute(1.0).iter().all(|v| v.is_finite()));
}

#[test]
fn tilt_shelf_pivots_around_center_frequency() {
    let center = db(FilterType::TiltShelf, 1000.0, 6.0, 0.707, 1000.0);
    let low = db(FilterType::TiltShelf, 1000.0, 6.0, 0.707, 20.0);
    let high = db(FilterType::TiltShelf, 1000.0, 6.0, 0.707, 20_000.0);
    assert!(center.abs() < 0.05, "center {center}");
    assert!((low + 3.0).abs() < 0.2, "low {low}");
    assert!((high - 3.0).abs() < 0.2, "high {high}");
}

#[test]
fn channel_mode_routes_left_right_mid_and_side_independently() {
    let mut band_l = BandParams::new(FilterType::Peak, 1000.0, -12.0, 1.0);
    band_l.channel = ChannelMode::Left;
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { bands: vec![band_l], limiter_ceiling_db: 20.0, ..Default::default() });
    let mut buf = sine_stereo(1000.0, 0.4, 0.4, 0.5);
    chain.process_interleaved(&mut buf);
    let g_l = 20.0 * (tail_rms(&buf, 0) / tail_rms(&sine_stereo(1000.0, 0.4, 0.4, 0.5), 0)).log10();
    let g_r = 20.0 * (tail_rms(&buf, 1) / tail_rms(&sine_stereo(1000.0, 0.4, 0.4, 0.5), 1)).log10();
    assert!((g_l + 12.0).abs() < 0.2, "left {g_l}");
    assert!(g_r.abs() < 0.05, "right {g_r}");

    let mut band_side = BandParams::new(FilterType::HighPass, 2000.0, 0.0, 0.707);
    band_side.channel = ChannelMode::Side;
    chain.reset();
    chain.apply(&EqSettings { bands: vec![band_side], limiter_ceiling_db: 20.0, ..Default::default() });
    let mut stereo = sine_stereo(100.0, 0.4, -0.4, 0.5); // pure side at 100 Hz
    chain.process_interleaved(&mut stereo);
    assert!(tail_rms(&stereo, 0) < 0.02, "side should be high-passed");
    let mut mono = sine_stereo(100.0, 0.4, 0.4, 0.5); // pure mid at 100 Hz
    chain.reset();
    chain.process_interleaved(&mut mono);
    assert!((tail_rms(&mono, 0) - 0.4 / 2f64.sqrt()).abs() < 0.01, "mid should be untouched");
}

#[test]
fn auto_preamp_compensates_peak_boost_and_limiter_reports_gr() {
    let s = EqSettings {
        bands: vec![BandParams::new(FilterType::Peak, 1000.0, 7.5, 1.0)],
        auto_preamp: true,
        ..Default::default()
    };
    let eff = s.effective_preamp_db(SR);
    assert!((eff + 7.5).abs() < 0.3, "effective preamp {eff}");

    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { limiter_ceiling_db: -6.0, ..Default::default() });
    let mut buf = sine_stereo(500.0, 0.9, 0.9, 0.05);
    chain.process_interleaved(&mut buf);
    let gr = chain.take_limiter_gr_db();
    assert!(gr < -4.0, "expected negative GR dB, got {gr}");
    let ceiling = db_to_lin(-6.0) as f32;
    assert!(buf.iter().all(|x| x.abs() <= ceiling + 1e-6));
}

#[test]
fn parameter_smoothing_avoids_step_discontinuity() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { preamp_db: 0.0, limiter_ceiling_db: 20.0, ..Default::default() });
    let mut warmup = vec![0.5f32; 512];
    chain.process_interleaved(&mut warmup);
    chain.apply(&EqSettings { preamp_db: -12.0, limiter_ceiling_db: 20.0, ..Default::default() });
    let mut ramp = vec![0.5f32; 3000];
    chain.process_interleaved(&mut ramp);
    let max_step = ramp.as_chunks::<2>().0.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0f32, f32::max);
    assert!(max_step < 0.01, "step jump {max_step} too large");
    assert!((*ramp.last().unwrap() - 0.5 * db_to_lin(-12.0) as f32).abs() < 0.01);
}

#[test]
fn exciter_tube_loudness_and_magic_boost_enhance_cleanly() {
    // Exciter generates upper harmonics from 5kHz material (2nd @ 10kHz, 3rd @ 15kHz)
    let mut hi = sine_stereo(5000.0, 0.35, 0.35, 0.5);
    run_effect(EffectSpec::Exciter(ExciterParams { freq: 4000.0, amount: 0.8, ..Default::default() }), &mut hi);
    assert!(hi.iter().all(|x| x.is_finite()));
    assert!(goertzel(&hi, 0, 10_000.0) > 0.002 || goertzel(&hi, 0, 15_000.0) > 0.01);

    // Tube generates 2nd harmonic warmth
    let mut tube = sine_stereo(500.0, 0.4, 0.4, 0.5);
    run_effect(EffectSpec::Tube(TubeParams { drive: 0.8, mix: 1.0, ..Default::default() }), &mut tube);
    assert!(tube.iter().all(|x| x.is_finite()));
    assert!(goertzel(&tube, 0, 1000.0) > 0.005);

    // Loudness boosts lows and highs relative to 1kHz midrange
    let mut low = sine_stereo(60.0, 0.2, 0.2, 0.5);
    run_effect(EffectSpec::Loudness(LoudnessParams { amount: 1.0, ..Default::default() }), &mut low);
    assert!(20.0 * (tail_rms(&low, 0) / (0.2 / 2f64.sqrt())).log10() > 4.0);

    // MagicBoost boosts quiet signals smoothly without exploding
    let mut quiet = sine_stereo(150.0, 0.05, 0.05, 0.5);
    run_effect(EffectSpec::MagicBoost(MagicBoostParams { amount: 0.8, clarity: 0.5, ..Default::default() }), &mut quiet);
    assert!(quiet.iter().all(|x| x.is_finite() && x.abs() < 1.0));
    assert!(tail_rms(&quiet, 0) > 0.05 / 2f64.sqrt());
}

#[test]
fn solo_band_isolates_only_selected_band() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings {
        bands: vec![
            BandParams::new(FilterType::Peak, 200.0, 12.0, 2.0),
            BandParams::new(FilterType::Peak, 2000.0, -12.0, 2.0),
        ],
        solo_band: Some(1),
        limiter_ceiling_db: 20.0,
        ..Default::default()
    });
    let mut low = sine_stereo(200.0, 0.2, 0.2, 0.4);
    chain.process_interleaved(&mut low);
    let g_low = 20.0 * (tail_rms(&low, 0) / (0.2 / 2f64.sqrt())).log10();
    assert!(g_low.abs() < 0.2, "band 0 should be muted when band 1 is soloed, got {g_low}");

    chain.reset();
    let mut hi = sine_stereo(2000.0, 0.2, 0.2, 0.4);
    chain.process_interleaved(&mut hi);
    let g_hi = 20.0 * (tail_rms(&hi, 0) / (0.2 / 2f64.sqrt())).log10();
    assert!((g_hi + 12.0).abs() < 0.3, "band 1 should remain active at -12dB, got {g_hi}");
}

fn tone_gain_db(s: &EqSettings, freq: f64) -> f64 {
    let mut chain = Chain::new(SR);
    chain.apply(s);
    let n = 48_000;
    let mut buf: Vec<f32> = (0..n).flat_map(|i| {
        let v = (0.1 * (2.0 * std::f64::consts::PI * freq * i as f64 / SR).sin()) as f32;
        [v, v]
    }).collect();
    chain.process_interleaved(&mut buf);
    let tail = &buf[buf.len() / 2..];
    let rms = (tail.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
    20.0 * (rms / (0.1 / 2f64.sqrt())).log10()
}

fn correction(gain: f64) -> Correction {
    Correction { name: "HP".into(), enabled: true, preamp_db: 0.0, bands: vec![BandParams::new(FilterType::Peak, 1000.0, gain, 1.0)], ..Default::default() }
}

#[test]
fn correction_and_sound_bands_stack() {
    let s = EqSettings {
        bands: vec![BandParams::new(FilterType::Peak, 1000.0, -3.0, 1.0)],
        correction: Some(correction(-6.0)),
        ..Default::default()
    };
    assert!((tone_gain_db(&s, 1000.0) + 9.0).abs() < 0.3);
    let off = EqSettings { correction: Some(Correction { enabled: false, ..correction(-6.0) }), ..s.clone() };
    assert!((tone_gain_db(&off, 1000.0) + 3.0).abs() < 0.3);
}

#[test]
fn processing_stages_bypass_independently_and_restore_live() {
    let mut s = EqSettings {
        bands: vec![BandParams::new(FilterType::Peak, 1000.0, 6.0, 1.0)],
        correction: Some(Correction { preamp_db: -2.0, ..correction(-4.0) }),
        preamp_db: -3.0,
        effects: vec![
            EffectSpec::StereoUtil(StereoUtilParams { swap_lr: true, ..Default::default() }),
            EffectSpec::StereoUtil(StereoUtilParams { enabled: false, swap_lr: true, ..Default::default() }),
        ],
        ..Default::default()
    };
    let mut chain = Chain::new(SR);
    let mut check = |s: &EqSettings, gain_db: f64, swapped: bool| {
        chain.apply(s);
        let mut buf = sine_stereo(1000.0, 0.1, 0.05, 0.5);
        chain.process_interleaved(&mut buf);
        let input = if swapped { [0.05, 0.1] } else { [0.1, 0.05] };
        for (ch, amplitude) in input.into_iter().enumerate() {
            let db = 20.0 * (tail_rms(&buf, ch) / (amplitude / 2f64.sqrt())).log10();
            assert!((db - gain_db).abs() < 0.2, "channel {ch}: {db} dB, expected {gain_db} dB");
        }
    };
    check(&s, -3.0, true);
    s.eq_bypass = true;
    s.auto_preamp = true;
    s.solo_band = Some(0);
    assert_eq!(s.effective_preamp_db(SR), -2.0);
    check(&s, -6.0, true);
    s.effects_bypass = true;
    check(&s, -6.0, false);
    s.eq_bypass = false;
    s.auto_preamp = false;
    s.solo_band = None;
    check(&s, -3.0, false);
    s.effects_bypass = false;
    check(&s, -3.0, true);
    s.bypass = true;
    check(&s, 0.0, false);
}

#[test]
fn solo_band_indexes_sound_bands_and_mutes_correction() {
    let s = EqSettings {
        bands: vec![BandParams::new(FilterType::Peak, 1000.0, -3.0, 1.0), BandParams::new(FilterType::Peak, 1000.0, -4.0, 1.0)],
        correction: Some(correction(-6.0)),
        solo_band: Some(1),
        ..Default::default()
    };
    assert!((tone_gain_db(&s, 1000.0) + 4.0).abs() < 0.3);
}

#[test]
fn auto_preamp_and_manual_preamp_include_correction() {
    let mut s = EqSettings { correction: Some(correction(6.0)), auto_preamp: true, ..Default::default() };
    assert!((s.effective_preamp_db(SR) + 6.0).abs() < 0.2);
    s.auto_preamp = false;
    s.preamp_db = -1.0;
    s.correction.as_mut().unwrap().preamp_db = -5.0;
    assert_eq!(s.effective_preamp_db(SR), -6.0);
}

#[test]
fn settings_without_correction_field_still_parse() {
    let s: EqSettings = serde_json::from_str(r#"{"bands":[],"preamp_db":-2.0,"balance":0.0,"limiter_ceiling_db":-0.3,"bypass":false,"effects":[]}"#).unwrap();
    assert!(s.correction.is_none());
    assert!(!serde_json::to_string(&s).unwrap().contains("correction"));
}

fn max_step(buf: &[f32], frames: std::ops::Range<usize>) -> f32 {
    let f = buf.as_chunks::<2>().0;
    frames.map(|i| (f[i][0] - f[i - 1][0]).abs().max((f[i][1] - f[i - 1][1]).abs())).fold(0.0, f32::max)
}

fn switch_steps(a: &EqSettings, b: &EqSettings, amp_l: f64, amp_r: f64) -> (f32, f32) {
    let mut out = sine_stereo(200.0, amp_l, amp_r, 1.2);
    let fr = |s: f64| (s * SR) as usize;
    let mut chain = Chain::new(SR);
    chain.apply(a);
    let (x, y) = out.split_at_mut((fr(0.6) + 60) * 2);
    chain.process_interleaved(x);
    chain.apply(b);
    chain.process_interleaved(y);
    let steady = max_step(&out, fr(0.3)..fr(0.6)).max(max_step(&out, fr(1.0)..fr(1.2)));
    (steady, max_step(&out, fr(0.6)..fr(1.0)))
}

fn click_failures(label: &str, a: &EqSettings, b: &EqSettings, amp_l: f64, amp_r: f64) -> Vec<String> {
    [(a, b, "on"), (b, a, "off")]
        .into_iter()
        .filter_map(|(from, to, dir)| {
            let (steady, switch) = switch_steps(from, to, amp_l, amp_r);
            (switch >= steady * 1.5 + 1e-4).then(|| format!("{label} {dir}: step {switch} vs steady {steady}"))
        })
        .collect()
}

fn assert_smooth(label: &str, a: &EqSettings, b: &EqSettings, amp_l: f64, amp_r: f64) {
    let f = click_failures(label, a, b, amp_l, amp_r);
    assert!(f.is_empty(), "{f:#?}");
}

fn boost_200() -> BandParams {
    BandParams::new(FilterType::Peak, 200.0, 12.0, 1.0)
}

#[test]
fn bypass_toggle_is_click_free() {
    let on = EqSettings { bands: vec![boost_200()], effects: vec![EffectSpec::Compressor(CompressorParams { makeup_db: 3.0, ..Default::default() })], ..Default::default() };
    let off = EqSettings { bypass: true, ..on.clone() };
    assert_smooth("bypass", &on, &off, 0.2, 0.15);
}

#[test]
fn correction_toggle_is_click_free() {
    let corr = Correction { name: "HP".into(), enabled: true, preamp_db: -3.0, bands: vec![BandParams::new(FilterType::Peak, 200.0, -9.0, 1.0), BandParams::new(FilterType::LowShelf, 100.0, 4.0, 0.7)], ..Default::default() };
    let on = EqSettings { bands: vec![boost_200(), BandParams::new(FilterType::HighShelf, 4000.0, 3.0, 0.7)], correction: Some(corr.clone()), ..Default::default() };
    let off = EqSettings { correction: Some(Correction { enabled: false, ..corr }), ..on.clone() };
    assert_smooth("correction", &on, &off, 0.2, 0.2);
}

#[test]
fn adding_and_removing_bands_is_click_free() {
    let few = EqSettings { bands: vec![BandParams::new(FilterType::Peak, 1000.0, 3.0, 1.0)], ..Default::default() };
    let more = EqSettings { bands: vec![BandParams::new(FilterType::Peak, 1000.0, 3.0, 1.0), boost_200(), BandParams::new(FilterType::Notch, 210.0, 0.0, 4.0)], ..Default::default() };
    assert_smooth("bands", &few, &more, 0.2, 0.2);
    let shifted = EqSettings { bands: vec![boost_200()], ..Default::default() };
    assert_smooth("remove first band", &more, &shifted, 0.2, 0.2);
}

#[test]
fn effect_toggles_and_level_changes_are_click_free() {
    let effects = [
        EffectSpec::Compressor(CompressorParams { makeup_db: 12.0, threshold_db: -30.0, ..Default::default() }),
        EffectSpec::Widener(WidenerParams { width: 0.0, enabled: true, ..Default::default() }),
        EffectSpec::Crossfeed(CrossfeedParams { level_db: 0.0, ..Default::default() }),
        EffectSpec::Tube(TubeParams { drive: 1.0, mix: 1.0, ..Default::default() }),
        EffectSpec::BassEnhancer(BassParams { amount: 1.0, ..Default::default() }),
        EffectSpec::Exciter(Default::default()),
        EffectSpec::Loudness(LoudnessParams { amount: 1.0, ..Default::default() }),
        EffectSpec::MagicBoost(MagicBoostParams { amount: 1.0, clarity: 1.0, ..Default::default() }),
    ];
    let mut failures = Vec::new();
    for e in effects {
        let on = EqSettings { effects: vec![e.clone()], ..Default::default() };
        let mut d = e.clone();
        d.set_enabled(false);
        let off = EqSettings { effects: vec![d], ..Default::default() };
        failures.extend(click_failures(&format!("{} toggle", e.name()), &on, &off, 0.2, 0.05));
        failures.extend(click_failures(&format!("{} add/remove", e.name()), &on, &EqSettings::default(), 0.2, 0.05));
    }
    let level = |makeup: f64, width: f64, mix: f64| EqSettings {
        effects: vec![
            EffectSpec::Compressor(CompressorParams { makeup_db: makeup, ..Default::default() }),
            EffectSpec::Widener(WidenerParams { width, enabled: true, ..Default::default() }),
            EffectSpec::Tube(TubeParams { drive: 1.0, mix, ..Default::default() }),
        ],
        ..Default::default()
    };
    failures.extend(click_failures("levels", &level(0.0, 1.0, 0.0), &level(12.0, 0.0, 1.0), 0.2, 0.05));
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn bypass_keeps_latency_constant_and_dry_aligned() {
    let flat = EqSettings { limiter_ceiling_db: 20.0, ..Default::default() };
    let by = EqSettings { bypass: true, ..flat.clone() };
    let input = sine_stereo(300.0, 0.3, 0.2, 0.6);
    let mut out = input.clone();
    let mut chain = Chain::new(SR);
    chain.apply(&flat);
    let delay = chain.latency_samples() * 2;
    for (i, part) in out.chunks_mut(4800).enumerate() {
        chain.apply(if i % 3 == 1 { &by } else { &flat });
        chain.process_interleaved(part);
    }
    assert_eq!(chain.latency_samples() * 2, delay);
    assert!(out[..delay].iter().all(|x| *x == 0.0));
    let err = out[delay..].iter().zip(&input).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(err < 1e-6, "bypass crossfade misaligned, error {err}");
}

#[test]
fn leaving_bypass_does_not_replay_stale_audio() {
    let on = EqSettings { bands: vec![BandParams::new(FilterType::Peak, 1000.0, 3.0, 1.0)], ..Default::default() };
    let by = EqSettings { bypass: true, ..on.clone() };
    let mut chain = Chain::new(SR);
    chain.apply(&on);
    let mut loud = sine_stereo(1000.0, 0.5, 0.5, 0.3);
    chain.process_interleaved(&mut loud);
    chain.apply(&by);
    let mut silence = vec![0.0f32; 48_000];
    chain.process_interleaved(&mut silence);
    chain.apply(&on);
    let mut after = vec![0.0f32; 4800];
    chain.process_interleaved(&mut after);
    let peak = after.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak < 1e-3, "stale audio after leaving bypass: {peak}");
}

#[test]
fn processing_stays_warm_while_bypassed() {
    let on = EqSettings { bands: vec![boost_200()], effects: vec![EffectSpec::Compressor(Default::default())], ..Default::default() };
    let by = EqSettings { bypass: true, ..on.clone() };
    let input = sine_stereo(200.0, 0.2, 0.1, 1.0);
    let (mut a, mut b) = (input.clone(), input.clone());
    let mut toggled = Chain::new(SR);
    let mut steady = Chain::new(SR);
    toggled.apply(&on);
    steady.apply(&on);
    for (i, (pa, pb)) in a.chunks_mut(9600).zip(b.chunks_mut(9600)).enumerate() {
        toggled.apply(if i == 1 { &by } else { &on });
        toggled.process_interleaved(pa);
        steady.process_interleaved(pb);
    }
    let tail = (0.6 * SR) as usize * 2;
    assert_eq!(&a[tail..], &b[tail..]);
}

#[test]
fn subnormal_input_is_flushed() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { bands: vec![BandParams::new(FilterType::Peak, 50.0, 6.0, 4.0)], ..Default::default() });
    let mut buf = vec![1e-40f32; 4096];
    chain.process_interleaved(&mut buf);
    assert!(buf.iter().all(|x| *x == 0.0 || x.is_normal()));
}

#[test]
fn removed_bands_and_effects_fade_out_to_exact_passthrough() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings {
        bands: vec![boost_200(), BandParams { channel: ChannelMode::Side, ..BandParams::new(FilterType::HighShelf, 3000.0, 6.0, 0.7) }],
        correction: Some(correction(-6.0)),
        effects: vec![EffectSpec::Tube(Default::default()), EffectSpec::Widener(Default::default())],
        limiter_ceiling_db: 20.0,
        ..Default::default()
    });
    let mut warm = sine_stereo(300.0, 0.2, 0.1, 0.3);
    chain.process_interleaved(&mut warm);
    chain.apply(&EqSettings { limiter_ceiling_db: 20.0, ..Default::default() });
    let mut settle = vec![0.0f32; 48_000];
    chain.process_interleaved(&mut settle);
    let orig = sine_stereo(300.0, 0.2, 0.1, 0.1);
    let mut buf = orig.clone();
    chain.process_interleaved(&mut buf);
    let delay = chain.latency_samples() * 2;
    assert_eq!(&buf[delay..], &orig[..orig.len() - delay]);
}

#[test]
fn unknown_or_malformed_effects_are_dropped_not_fatal() {
    let s: EqSettings = serde_json::from_str(r#"{"preamp_db":-2.0,"effects":[1,"x",{"kind":"Nope"},{"kind":"Widener","width":1.5},{"kind":"Tube","drive":"hot"}]}"#).unwrap();
    assert_eq!(s.preamp_db, -2.0);
    assert_eq!(s.effects, vec![EffectSpec::Widener(WidenerParams { width: 1.5, ..Default::default() })]);
    assert!(serde_json::from_str::<EqSettings>("{}").unwrap().effects.is_empty());
}

#[test]
fn band_role_is_optional_and_lenient() {
    let old = r#"{"kind":"LowShelf","freq":105.0,"gain_db":4.5,"q":0.7,"enabled":true}"#;
    let b: BandParams = serde_json::from_str(old).unwrap();
    assert_eq!(b, BandParams::new(FilterType::LowShelf, 105.0, 4.5, 0.7));
    assert!(!serde_json::to_string(&b).unwrap().contains("role"));

    let bass = BandParams { role: BandRole::Bass, ..b };
    let json = serde_json::to_string(&bass).unwrap();
    assert!(json.contains(r#""role":"bass""#));
    assert_eq!(serde_json::from_str::<BandParams>(&json).unwrap(), bass);

    for (raw, role) in [("", BandRole::None), ("mid", BandRole::Mid), ("treble", BandRole::Treble), ("sparkle", BandRole::None)] {
        let j = format!(r#"{{"kind":"Peak","freq":1000.0,"gain_db":0.0,"q":0.7,"enabled":true,"role":"{raw}"}}"#);
        assert_eq!(serde_json::from_str::<BandParams>(&j).unwrap().role, role, "{raw}");
    }
}

fn transition_dip(a: &EqSettings, b: &EqSettings, freq: f64) -> (f64, usize, usize) {
    let mut chain = Chain::new(SR);
    chain.apply(a);
    let before = chain.latency_samples();
    let mut buf = sine_stereo(freq, 0.1, 0.1, 1.0);
    let (x, y) = buf.split_at_mut((0.4 * SR) as usize * 2);
    chain.process_interleaved(x);
    chain.apply(b);
    chain.process_interleaved(y);
    let frames = buf.as_chunks::<2>().0;
    let rms = |start: usize| (frames[start..start + 64].iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / 64.0).sqrt();
    let fr = |s: f64| (s * SR) as usize;
    let steady = rms(fr(0.3));
    let dip = (fr(0.4)..fr(0.95)).step_by(16).map(rms).fold(f64::MAX, f64::min);
    (dip / steady, before, chain.latency_samples())
}

#[test]
fn latent_effect_transitions_have_no_comb_and_constant_latency() {
    let tube = |enabled| EffectSpec::Tube(TubeParams { enabled, drive: 0.0, mix: 1.0, ..Default::default() });
    let exciter = EffectSpec::Exciter(ExciterParams { amount: 0.0, ..Default::default() });
    let fx = |effects: Vec<EffectSpec>| EqSettings { effects, limiter_ceiling_db: 20.0, ..Default::default() };
    let cases = [
        ("toggle", fx(vec![tube(true)]), fx(vec![tube(false)])),
        ("add", fx(vec![]), fx(vec![exciter.clone()])),
        ("swap", fx(vec![EffectSpec::Widener(WidenerParams { width: 1.0, enabled: true, ..Default::default() })]), fx(vec![tube(true)])),
        ("behind", fx(vec![exciter.clone()]), fx(vec![exciter.clone(), tube(true)])),
        ("bypass", fx(vec![exciter.clone()]), EqSettings { bypass: true, ..fx(vec![exciter.clone()]) }),
    ];
    let mut failures = Vec::new();
    for (label, a, b) in &cases {
        for freq in [2250.0, 3000.0, 9750.0, 10_000.0] {
            for (dir, from, to) in [("on", a, b), ("off", b, a)] {
                let (ratio, l0, l1) = transition_dip(from, to, freq);
                if ratio < 0.9 || l0 != l1 {
                    failures.push(format!("{label} {dir} @ {freq} Hz: level {ratio:.3}, latency {l0} -> {l1}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn reported_latency_is_exact_with_oversampled_effects_bypass_and_list_edits() {
    let exciter = EqSettings { effects: vec![EffectSpec::Exciter(ExciterParams { amount: 0.0, ..Default::default() })], limiter_ceiling_db: 20.0, ..Default::default() };
    let empty = EqSettings { limiter_ceiling_db: 20.0, ..Default::default() };
    let bypassed = EqSettings { bypass: true, ..exciter.clone() };
    let input = sine_stereo(2250.0, 0.3, 0.2, 2.4);
    let mut out = input.clone();
    let mut chain = Chain::new(SR);
    chain.apply(&exciter);
    let delay = chain.latency_samples() * 2;
    let part = (0.4 * SR) as usize * 2;
    let plan = [&exciter, &bypassed, &exciter, &empty, &exciter, &exciter];
    for (cfg, chunk) in plan.iter().zip(out.chunks_mut(part)) {
        chain.apply(cfg);
        chain.process_interleaved(chunk);
    }
    let settled = |i: usize| i * part + (0.2 * SR) as usize * 2..(i + 1) * part;
    assert!(out[..delay].iter().all(|x| *x == 0.0));
    assert_eq!(&out[delay..part], &input[..part - delay]);
    for i in [1, 2, 3, 4, 5] {
        let r = settled(i);
        let err = out[r.clone()].iter().zip(&input[r.start - delay..r.end - delay]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-6, "segment {i} misaligned, error {err}");
    }
    let err = out[part..2 * part].iter().zip(&input[part - delay..2 * part - delay]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(err < 1e-6, "bypass crossfade misaligned, error {err}");
}

#[test]
fn oversampled_effects_beyond_the_latency_budget_fall_back_without_comb() {
    let exciter = EffectSpec::Exciter(ExciterParams { amount: 0.0, ..Default::default() });
    let tube = EffectSpec::Tube(TubeParams { drive: 0.0, mix: 1.0, ..Default::default() });
    let two = EqSettings { effects: vec![exciter.clone(), tube.clone()], limiter_ceiling_db: 20.0, ..Default::default() };
    let three = EqSettings { effects: vec![exciter.clone(), tube, exciter], ..two.clone() };
    for freq in [2250.0, 9750.0] {
        for (from, to) in [(&two, &three), (&three, &two)] {
            let (ratio, l0, l1) = transition_dip(from, to, freq);
            assert!(ratio > 0.9 && l0 == l1, "{freq} Hz: level {ratio:.3}, latency {l0} -> {l1}");
        }
    }
}

fn corr_db(c: &Correction, at: f64) -> f64 {
    c.effective_bands().map(|b| Coeffs::design(&b, SR).magnitude_db(at, SR)).sum()
}

fn headphone() -> Correction {
    Correction {
        name: "HP".into(),
        preamp_db: -6.0,
        bands: vec![
            BandParams::new(FilterType::LowShelf, 105.0, 4.0, 0.7),
            BandParams::new(FilterType::Peak, 60.0, 5.0, 4.0),
            BandParams::new(FilterType::Peak, 1000.0, -4.0, 4.0),
            BandParams::new(FilterType::Peak, 6000.0, 6.0, 4.0),
            BandParams::new(FilterType::HighPass, 15.0, 0.0, 0.7),
        ],
        ..Default::default()
    }
}

fn adjusted(adjust: CorrectionAdjust) -> Correction {
    Correction { adjust, ..headphone() }
}

#[test]
fn strength_zero_is_flat_and_half_is_half_the_db_at_band_centres() {
    let flat = adjusted(CorrectionAdjust { strength: 0.0, ..Default::default() });
    for f in [20.0, 60.0, 105.0, 1000.0, 6000.0, 15_000.0] {
        assert!(corr_db(&flat, f).abs() < 1e-9, "{f} Hz: {}", corr_db(&flat, f));
    }
    assert_eq!(flat.effective_preamp_db(), 0.0);
    assert!(flat.effective_bands().all(|b| b.kind != FilterType::HighPass || !b.enabled));

    let full = headphone();
    let half = adjusted(CorrectionAdjust { strength: 50.0, ..Default::default() });
    for f in [1000.0, 6000.0] {
        let (a, b) = (corr_db(&full, f), corr_db(&half, f));
        assert!((b - a / 2.0).abs() < 0.05, "{f} Hz: full {a} half {b}");
    }
    assert!((corr_db(&half, 1000.0) + 2.0).abs() < 0.1);
    assert!((corr_db(&half, 6000.0) - 3.0).abs() < 0.1);
    assert_eq!(half.effective_preamp_db(), -3.0);
    assert!(half.effective_bands().any(|b| b.kind == FilterType::HighPass && b.enabled), "gainless filters stay in until strength reaches 0");
}

#[test]
fn bass_shelf_lifts_the_low_end_only() {
    let c = Correction { adjust: CorrectionAdjust { bass_db: 6.0, ..Default::default() }, ..Default::default() };
    assert!((corr_db(&c, 20.0) - 6.0).abs() < 0.3, "{}", corr_db(&c, 20.0));
    assert!((corr_db(&c, 105.0) - 3.0).abs() < 0.05, "{}", corr_db(&c, 105.0));
    assert!(corr_db(&c, 1000.0).abs() < 0.25);
    assert!(corr_db(&c, 10_000.0).abs() < 0.01);
    assert_eq!(c.effective_preamp_db(), -6.0);
}

#[test]
fn tilt_pivots_at_1k_and_reaches_tilt_db_at_the_ends() {
    let c = Correction { adjust: CorrectionAdjust { tilt_db: 3.0, ..Default::default() }, ..Default::default() };
    assert!(corr_db(&c, 1000.0).abs() < 0.01);
    assert!((corr_db(&c, 20.0) + 3.0).abs() < 0.1, "{}", corr_db(&c, 20.0));
    assert!((corr_db(&c, 20_000.0) - 3.0).abs() < 0.2, "{}", corr_db(&c, 20_000.0));
    let (lo, hi) = (corr_db(&c, 300.0), corr_db(&c, 3000.0));
    assert!((-2.8..-1.0).contains(&lo) && (1.0..2.8).contains(&hi), "{lo} {hi}");
    assert!(corr_db(&c, 100.0) < lo && corr_db(&c, 10_000.0) > hi);
    assert_eq!(c.effective_preamp_db(), -3.0);
    let dark = Correction { adjust: CorrectionAdjust { tilt_db: -2.0, bass_db: 4.0, ..Default::default() }, ..Default::default() };
    assert!((corr_db(&dark, 20_000.0) + 2.0).abs() < 0.2);
    assert_eq!(dark.effective_preamp_db(), -6.0);
}

#[test]
fn keep_bass_neutralises_the_low_part_in_place() {
    let full = headphone();
    let kept = adjusted(CorrectionAdjust { keep_bass: true, ..Default::default() });
    assert_eq!(kept.effective_bands().count(), full.bands.len(), "positions never shift");
    assert!(corr_db(&full, 60.0) > 8.0);
    assert!(corr_db(&kept, 60.0).abs() < 0.05, "{}", corr_db(&kept, 60.0));
    assert!(corr_db(&kept, 30.0).abs() < 0.05);
    assert!((corr_db(&kept, 1000.0) - corr_db(&full, 1000.0)).abs() < 0.05);
    assert!((corr_db(&kept, 6000.0) - corr_db(&full, 6000.0)).abs() < 0.05);
    let with_bass = adjusted(CorrectionAdjust { keep_bass: true, bass_db: 3.0, ..Default::default() });
    assert!((corr_db(&with_bass, 20.0) - 3.0).abs() < 0.3, "the bass preference still applies");
}

#[test]
fn full_correction_plus_extras_fits_the_bank() {
    let c = Correction { bands: vec![BandParams::new(FilterType::Peak, 1000.0, 1.0, 1.0); 40], adjust: CorrectionAdjust { bass_db: 2.0, ..Default::default() }, ..Default::default() };
    assert_eq!(c.effective_bands().count(), MAX_CORRECTION_BANDS + 2);
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { correction: Some(c), ..Default::default() });
    let mut buf = vec![0.01f32; 512];
    chain.process_interleaved(&mut buf);
    assert!(buf.iter().all(|x| x.is_finite()));
}

#[test]
fn adjustments_reach_the_chain_and_auto_preamp() {
    let c = Correction { adjust: CorrectionAdjust { strength: 50.0, ..Default::default() }, ..correction(-6.0) };
    let s = EqSettings { correction: Some(c), limiter_ceiling_db: 20.0, ..Default::default() };
    assert!((tone_gain_db(&s, 1000.0) + 3.0).abs() < 0.3);
    let boosted = Correction { adjust: CorrectionAdjust { strength: 50.0, ..Default::default() }, ..correction(8.0) };
    let auto = EqSettings { correction: Some(boosted), auto_preamp: true, ..Default::default() };
    assert!((auto.effective_preamp_db(SR) + 4.0).abs() < 0.2, "{}", auto.effective_preamp_db(SR));
}

#[test]
fn adjustment_changes_are_click_free() {
    let base = EqSettings { correction: Some(headphone()), ..Default::default() };
    for (label, adjust) in [
        ("strength", CorrectionAdjust { strength: 20.0, ..Default::default() }),
        ("bass", CorrectionAdjust { bass_db: 8.0, ..Default::default() }),
        ("tilt", CorrectionAdjust { tilt_db: -4.0, ..Default::default() }),
        ("keep bass", CorrectionAdjust { keep_bass: true, ..Default::default() }),
    ] {
        let to = EqSettings { correction: Some(adjusted(adjust)), ..base.clone() };
        assert_smooth(label, &base, &to, 0.2, 0.2);
    }
}

#[test]
fn correction_adjustments_are_optional_in_json() {
    let old: Correction = serde_json::from_str(r#"{"name":"HD 650","enabled":true,"preamp_db":-6.2,"bands":[{"kind":"Peak","freq":20.0,"gain_db":5.5,"q":0.5,"enabled":true}]}"#).unwrap();
    assert!(old.adjust.is_default());
    let text = serde_json::to_string(&old).unwrap();
    for key in ["strength", "bass_db", "tilt_db", "keep_bass"] {
        assert!(!text.contains(key), "{text}");
    }
    let c = Correction { adjust: CorrectionAdjust { strength: 70.0, bass_db: 3.0, tilt_db: -1.0, keep_bass: true }, ..old };
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["strength"], 70.0);
    assert_eq!(v["bass_db"], 3.0);
    assert_eq!(v["tilt_db"], -1.0);
    assert_eq!(v["keep_bass"], true);
    assert_eq!(serde_json::from_value::<Correction>(v).unwrap(), c);
    let partial: Correction = serde_json::from_str(r#"{"name":"x","bass_db":2}"#).unwrap();
    assert_eq!(partial.adjust, CorrectionAdjust { bass_db: 2.0, ..Default::default() });
}

#[test]
fn edits_around_oversampled_effects_keep_them_at_4x_without_comb() {
    let e = EffectSpec::Exciter(ExciterParams { amount: 0.0, ..Default::default() });
    let t = EffectSpec::Tube(TubeParams { drive: 0.0, mix: 1.0, ..Default::default() });
    let w = EffectSpec::Widener(WidenerParams { width: 1.0, enabled: true, ..Default::default() });
    let fx = |effects: Vec<EffectSpec>| EqSettings { effects, limiter_ceiling_db: 20.0, ..Default::default() };
    let cases = [
        ("insert front", fx(vec![e.clone(), t.clone()]), fx(vec![w.clone(), e.clone(), t.clone()]), vec![0, 32, 32], false),
        ("remove front", fx(vec![w.clone(), e.clone(), t.clone()]), fx(vec![e.clone(), t.clone()]), vec![32, 32], false),
        ("insert middle", fx(vec![e.clone(), t.clone()]), fx(vec![e.clone(), w.clone(), t.clone()]), vec![32, 0, 32], false),
        ("reorder", fx(vec![e.clone(), t.clone()]), fx(vec![t.clone(), e.clone()]), vec![32, 32], true),
        ("remove ahead of capped", fx(vec![e.clone(), t.clone(), e.clone()]), fx(vec![t.clone(), e.clone()]), vec![32, 32], true),
    ];
    let mut failures = Vec::new();
    for (label, a, b, want, gated) in &cases {
        let mut chain = Chain::new(SR);
        chain.apply(a);
        let mut buf = sine_stereo(1000.0, 0.1, 0.1, 1.0);
        let (x, y) = buf.split_at_mut((0.4 * SR) as usize * 2);
        chain.process_interleaved(x);
        chain.apply(b);
        let mut closed = false;
        for chunk in y.chunks_mut(64) {
            chain.process_interleaved(chunk);
            closed |= chain.fx_gate_closing();
        }
        if closed != *gated {
            failures.push(format!("{label}: effects gate closed {closed}, want {gated}"));
        }
        if chain.fx_latencies() != *want {
            failures.push(format!("{label}: latencies {:?}, want {want:?}", chain.fx_latencies()));
        }
        for freq in [2250.0, 9750.0] {
            for (dir, from, to) in [("on", a, b), ("off", b, a)] {
                let (ratio, l0, l1) = transition_dip(from, to, freq);
                if ratio < 0.9 || l0 != l1 {
                    failures.push(format!("{label} {dir} @ {freq} Hz: level {ratio:.3}, latency {l0} -> {l1}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn rapid_effect_list_churn_stays_within_capacity_and_budget() {
    let kinds = [
        EffectSpec::Compressor(Default::default()),
        EffectSpec::Widener(Default::default()),
        EffectSpec::Exciter(Default::default()),
        EffectSpec::Tube(Default::default()),
        EffectSpec::Loudness(Default::default()),
    ];
    let mut chain = Chain::new(SR);
    let mut buf = sine_stereo(500.0, 0.3, 0.3, 0.5);
    let mut seed = 1u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % n
    };
    for chunk in buf.chunks_mut(64) {
        let len = 1 + next(MAX_EFFECTS);
        let effects = (0..len).map(|_| kinds[next(kinds.len())].clone()).collect();
        chain.apply(&EqSettings { effects, ..Default::default() });
        chain.process_interleaved(chunk);
    }
    assert!(buf.iter().all(|x| x.is_finite()));
    assert!(chain.fx_latencies().iter().sum::<usize>() <= 64);
}

fn graphic_10(gains: [f64; 10]) -> EqSettings {
    let bands = crate::graphic::GRAPHIC_10_FREQS.iter().zip(gains).map(|(&f, g)| BandParams::new(FilterType::Peak, f, g, crate::graphic::GRAPHIC_10_Q)).collect();
    EqSettings { bands, graphic_compensation: true, ..Default::default() }
}

#[test]
fn graphic_compensation_defaults_on_and_round_trips() {
    let omitted: EqSettings = serde_json::from_str(r#"{"bands":[],"preamp_db":0.0,"balance":0.0,"limiter_ceiling_db":-0.3,"bypass":false,"effects":[]}"#).unwrap();
    assert!(omitted.graphic_compensation);
    assert!(EqSettings::default().graphic_compensation);
    let off = EqSettings { graphic_compensation: false, ..graphic_10([0.0; 10]) };
    let back_off: EqSettings = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
    assert!(!back_off.graphic_compensation);
    let on = graphic_10([0.0; 10]);
    let back: EqSettings = serde_json::from_str(&serde_json::to_string(&on).unwrap()).unwrap();
    assert!(back.graphic_compensation);
}

#[test]
fn engine_settings_carry_compensated_gains_and_play_the_sliders() {
    let s = graphic_10([0.0, 2.0, 4.0, -3.0, 0.0, 6.0, 6.0, -4.0, 3.0, 0.0]);
    let e = s.for_engine(SR);
    assert!(!e.graphic_compensation);
    assert_eq!(e.bands.iter().map(|b| b.gain_db).collect::<Vec<_>>(), s.graphic_gains(SR).unwrap());
    assert_eq!(e.for_engine(SR).bands, e.bands, "resolving twice changes nothing");
    assert_eq!(s.effective_sound_bands(SR), e.bands);
    for (i, f) in [(5, 1000.0), (6, 2000.0), (2, 125.0), (7, 4000.0)] {
        let got = tone_gain_db(&e, f);
        assert!((got - s.bands[i].gain_db).abs() < 0.2, "{f} Hz: {got}");
    }
    assert!(tone_gain_db(&EqSettings { graphic_compensation: false, ..s.clone() }, 1000.0) > 6.5);
    let off = EqSettings { graphic_compensation: false, ..s };
    assert!(off.graphic_gains(SR).is_none());
    assert_eq!(off.for_engine(SR).bands, off.bands);
}

#[test]
fn auto_preamp_follows_the_compensated_response() {
    let s = EqSettings { auto_preamp: true, ..graphic_10([0.0, 0.0, 0.0, 0.0, 0.0, 6.0, 6.0, 0.0, 0.0, 0.0]) };
    let comp = s.effective_preamp_db(SR);
    let raw = EqSettings { graphic_compensation: false, ..s.clone() }.effective_preamp_db(SR);
    assert!(comp > raw + 0.5, "{comp} vs {raw}");
    assert!((comp - s.for_engine(SR).effective_preamp_db(SR)).abs() < 1e-12);
}

#[test]
fn chain_apply_never_solves() {
    let s = EqSettings { auto_preamp: true, ..graphic_10([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 5.0, 4.0, 3.0, 2.0]) };
    let before = crate::graphic::SOLVES.with(|c| c.get());
    let mut chain = Chain::new(SR);
    chain.apply(&s);
    chain.apply(&s.for_engine(SR));
    let after_engine = crate::graphic::SOLVES.with(|c| c.get());
    assert_eq!(after_engine - before, 1, "only for_engine solves");
    let mut buf = vec![0.1f32; 512];
    chain.process_interleaved(&mut buf);
    chain.apply(&s);
    assert_eq!(crate::graphic::SOLVES.with(|c| c.get()), after_engine);
}

struct CountingAlloc;

thread_local! {
    static ARMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ALLOCS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static FREES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Heap allocations, frees and reallocations made by this thread while `f` runs.
pub(crate) fn heap_events(f: impl FnOnce()) -> usize {
    let before = ALLOCS.with(|c| c.get()) + FREES.with(|c| c.get());
    ARMED.with(|a| a.set(true));
    f();
    ARMED.with(|a| a.set(false));
    ALLOCS.with(|c| c.get()) + FREES.with(|c| c.get()) - before
}

unsafe impl std::alloc::GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        if ARMED.with(|a| a.get()) {
            ALLOCS.with(|c| c.set(c.get() + 1));
        }
        unsafe { std::alloc::System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = FREES.try_with(|c| c.set(c.get() + 1));
        }
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
        }
        unsafe { std::alloc::System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static COUNTING: CountingAlloc = CountingAlloc;

#[test]
fn applying_compensated_settings_on_the_audio_thread_does_not_allocate() {
    let a = EqSettings { auto_preamp: true, ..graphic_10([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 5.0, 4.0, 3.0, 2.0]) };
    let b = EqSettings { auto_preamp: true, ..graphic_10([-4.0, 6.0, -2.0, 8.0, 0.0, -6.0, 3.0, 3.0, -1.0, 5.0]) };
    let (ea, eb) = (a.for_engine(SR), b.for_engine(SR));
    let mut chain = Chain::new(SR);
    chain.apply(&ea);
    let mut buf = vec![0.1f32; 1024];
    chain.process_interleaved(&mut buf);
    ARMED.with(|x| x.set(true));
    chain.apply(&eb);
    chain.process_interleaved(&mut buf);
    chain.apply(&b);
    chain.process_interleaved(&mut buf);
    ARMED.with(|x| x.set(false));
    assert_eq!(ALLOCS.with(|c| c.get()), 0);
    ARMED.with(|x| x.set(true));
    let probe = std::hint::black_box(Box::new(1u64));
    ARMED.with(|x| x.set(false));
    drop(probe);
    assert_eq!(ALLOCS.with(|c| c.get()), 1, "the counter sees allocations");
}

#[test]
fn bass_enhancer_advanced_controls_and_backward_compat() {
    // Old 2-field JSON deserializes cleanly with defaults
    let old: EqSettings = serde_json::from_str(r#"{"effects":[{"kind":"BassEnhancer","freq":90.0,"amount":0.7}]}"#).unwrap();
    assert_eq!(old.effects, vec![EffectSpec::BassEnhancer(BassParams { freq: 90.0, amount: 0.7, ..Default::default() })]);

    // Listen mode solos harmonics (removes 60 Hz fundamental)
    let mut listen_buf = sine_stereo(60.0, 0.3, 0.3, 1.5);
    run_effect(EffectSpec::BassEnhancer(BassParams { freq: 80.0, amount: 0.8, listen: true, ..Default::default() }), &mut listen_buf);
    let f60 = goertzel(&listen_buf, 0, 60.0);
    let h180 = goertzel(&listen_buf, 0, 180.0);
    assert!(f60 < 0.03, "listen should strip fundamental, got {f60}");
    assert!(h180 > 0.01, "listen should keep generated harmonics, got {h180}");

    // Even character (0.0) generates 2nd harmonic (120 Hz)
    let mut even_buf = sine_stereo(60.0, 0.3, 0.3, 1.5);
    run_effect(EffectSpec::BassEnhancer(BassParams { freq: 80.0, amount: 0.8, character: 0.0, harmonics: 0.8, ..Default::default() }), &mut even_buf);
    assert!(goertzel(&even_buf, 0, 120.0) > 0.005, "even character should add 2nd harmonic");

    // Floor active attenuates sub-sonic 25 Hz rumble when floor_hz = 80 Hz
    let mut sub = sine_stereo(25.0, 0.3, 0.3, 1.5);
    let in_rms = tail_rms(&sub, 0);
    run_effect(EffectSpec::BassEnhancer(BassParams { freq: 80.0, amount: 0.0, floor_hz: 80.0, floor_active: true, ..Default::default() }), &mut sub);
    assert!(20.0 * (tail_rms(&sub, 0) / in_rms).log10() < -12.0);
}

#[test]
fn compressor_widener_exciter_tube_advanced_params() {
    // Compressor soft knee, mix, rms_mode, sc_hpf_hz
    let mut buf = sine_stereo(50.0, 0.5, 0.5, 1.5);
    let in_rms = tail_rms(&buf, 0);
    run_effect(
        EffectSpec::Compressor(CompressorParams { threshold_db: -24.0, ratio: 8.0, sc_hpf_hz: 200.0, ..Default::default() }),
        &mut buf,
    );
    // 50 Hz is filtered by 200 Hz sidechain HPF, so almost no compression occurs
    assert!((20.0 * (tail_rms(&buf, 0) / in_rms).log10()).abs() < 1.0);

    // Parallel mix = 0.0 leaves signal uncompressed
    let mut dry_mix = sine_stereo(1000.0, 0.5, 0.5, 1.0);
    run_effect(EffectSpec::Compressor(CompressorParams { threshold_db: -30.0, ratio: 10.0, mix: 0.0, ..Default::default() }), &mut dry_mix);
    assert!((20.0 * (tail_rms(&dry_mix, 0) / in_rms).log10()).abs() < 0.05);

    // RMS mode & soft knee stay finite and reduce loud tone
    let mut rms_buf = sine_stereo(1000.0, 0.5, 0.5, 2.0);
    run_effect(EffectSpec::Compressor(CompressorParams { threshold_db: -20.0, ratio: 4.0, knee_db: 12.0, rms_mode: true, ..Default::default() }), &mut rms_buf);
    assert!(20.0 * (tail_rms(&rms_buf, 0) / in_rms).log10() < -2.0);

    // Widener bass_mono_hz centers 60 Hz side energy while widening 2000 Hz
    let mut low_side = sine_stereo(60.0, 0.4, -0.4, 1.0);
    run_effect(EffectSpec::Widener(WidenerParams { width: 2.0, bass_mono_hz: 150.0, ..Default::default() }), &mut low_side);
    assert!(tail_rms(&low_side, 0) < 0.05, "60 Hz side should be mono-summed");
}

#[test]
fn deesser_reverb_autogain_stereoutil_and_convolver_work() {
    // DeEsser attenuates loud 6500 Hz sibilance while leaving 300 Hz untouched
    let mut sib = sine_stereo(6500.0, 0.5, 0.5, 0.8);
    let sib_in = tail_rms(&sib, 0);
    run_effect(EffectSpec::DeEsser(DeEsserParams { freq: 6500.0, threshold_db: -24.0, amount: 0.8, ..Default::default() }), &mut sib);
    assert!(20.0 * (tail_rms(&sib, 0) / sib_in).log10() < -3.0, "de-esser should reduce 6.5 kHz");

    let mut body = sine_stereo(300.0, 0.5, 0.5, 0.8);
    let body_in = tail_rms(&body, 0);
    run_effect(EffectSpec::DeEsser(DeEsserParams { freq: 6500.0, threshold_db: -24.0, amount: 0.8, ..Default::default() }), &mut body);
    assert!((20.0 * (tail_rms(&body, 0) / body_in).log10()).abs() < 0.3, "de-esser should spare 300 Hz");

    // Reverb creates decaying tail after impulse
    let mut imp = vec![0.0f32; 48_000];
    imp[0] = 0.8;
    imp[1] = 0.8;
    run_effect(EffectSpec::Reverb(ReverbParams { room_size: 0.7, mix: 0.5, pre_delay_ms: 0.0, ..Default::default() }), &mut imp);
    let tail_energy: f32 = imp[24_000..].iter().map(|x| x * x).sum();
    assert!(tail_energy > 1e-4 && imp.iter().all(|x| x.is_finite()));

    // AutoGain boosts quiet signal toward target_lufs
    let mut quiet = sine_stereo(1000.0, 0.03, 0.03, 2.0);
    let q_in = tail_rms(&quiet, 0);
    run_effect(EffectSpec::AutoGain(AutoGainParams { target_lufs: -12.0, max_boost_db: 12.0, speed: 1.0, ..Default::default() }), &mut quiet);
    assert!(tail_rms(&quiet, 0) > q_in * 1.5);

    // StereoUtil: swap, invert, mono
    let mut util = [0.4f32, -0.2f32].repeat(512);
    run_effect(EffectSpec::StereoUtil(StereoUtilParams { swap_lr: true, invert_l: true, ..Default::default() }), &mut util);
    let delay = Chain::new(SR).latency_samples() * 2;
    let last = util.len() - 2;
    assert!((util[last] - 0.2).abs() < 1e-4 && (util[last + 1] - 0.4).abs() < 1e-4);
    let _ = delay;

    // Convolver: exact delta IR alignment at k=0, k=10, k=256 (first tail partition), k=300
    for k in [0usize, 10, 256, 300] {
        let mut h = vec![0.0f32; k + 1];
        h[k] = 1.0;
        let ir = convolver::prepare_ir_channels("delta", &[h], SR).unwrap();
        let mut conv = convolver::ConvolverState::new(ir);
        let mut out_l = Vec::new();
        for n in 0..400 {
            let x = if n == 5 { 0.75 } else { 0.0 };
            let (yl, _) = conv.process_sample(x, x);
            out_l.push(yl);
        }
        for (n, &y) in out_l.iter().enumerate() {
            let want = if n == 5 + k { 0.75 } else { 0.0 };
            assert!((y - want).abs() < 1e-5, "k={k} n={n} got {y} want {want}");
        }
    }
}

#[test]
fn wav_parser_supports_pcm16_and_float32() {
    // Minimal 16-bit stereo PCM WAV with 2 frames
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + 8).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&2u16.to_le_bytes()); // 2 ch
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&8u32.to_le_bytes());
    wav.extend_from_slice(&16384i16.to_le_bytes());
    wav.extend_from_slice(&(-16384i16).to_le_bytes());
    wav.extend_from_slice(&0i16.to_le_bytes());
    wav.extend_from_slice(&0i16.to_le_bytes());
    let (ch, sr) = convolver::parse_wav(&wav).unwrap();
    assert_eq!(sr, 48_000.0);
    assert_eq!(ch.len(), 2);
    assert!((ch[0][0] - 0.5).abs() < 1e-4 && (ch[1][0] + 0.5).abs() < 1e-4);
}

struct Gain(f32);
impl BlockProcessor for Gain {
    fn process(&mut self, buf: &mut [f32]) {
        buf.iter_mut().for_each(|x| *x *= self.0);
    }
}

fn au_spec(enabled: bool) -> EffectSpec {
    EffectSpec::AudioUnit(AuSpec { enabled, name: "mock".into(), ..Default::default() })
}

#[test]
fn audio_unit_slots_run_in_order_after_effects_and_before_limiter() {
    let mut chain = Chain::new(SR);
    let delay = chain.latency_samples() * 2;
    assert!(chain.install_processor(0, Some(Box::new(Gain(0.5)))).is_none());
    assert!(chain.install_processor(1, Some(Box::new(Gain(4.0)))).is_none());
    chain.apply(&EqSettings { effects: vec![au_spec(true), au_spec(true)], limiter_ceiling_db: 20.0, ..Default::default() });
    let mut buf = vec![0.1f32; delay + 8];
    chain.process_interleaved(&mut buf);
    assert!(buf[delay..].iter().all(|x| (x - 0.2).abs() < 1e-6));
    chain.reset();
    chain.apply(&EqSettings { effects: vec![au_spec(false), au_spec(true)], limiter_ceiling_db: 20.0, ..Default::default() });
    let mut buf = vec![0.1f32; delay + 8];
    chain.process_interleaved(&mut buf);
    assert!(buf[delay..].iter().all(|x| (x - 0.4).abs() < 1e-6));
    let fade = (0.02 * SR) as usize * 2;
    let active = EqSettings { effects: vec![au_spec(true), au_spec(true)], limiter_ceiling_db: 20.0, ..Default::default() };
    chain.apply(&EqSettings { effects_bypass: true, ..active.clone() });
    let mut buf = vec![0.1f32; delay + fade + 8];
    chain.process_interleaved(&mut buf);
    assert!(buf[delay + fade..].iter().all(|x| (x - 0.1).abs() < 1e-6));
    chain.apply(&active);
    let mut buf = vec![0.1f32; delay + fade + 8];
    chain.process_interleaved(&mut buf);
    assert!(buf[delay + fade..].iter().all(|x| (x - 0.2).abs() < 1e-6));
    chain.apply(&EqSettings { bypass: true, ..active });
    let mut buf = vec![0.1f32; delay + fade + 8];
    chain.process_interleaved(&mut buf);
    assert!(buf[delay + fade..].iter().all(|x| (x - 0.1).abs() < 1e-6));
    chain.reset();
    chain.apply(&EqSettings { effects: vec![au_spec(true)], limiter_ceiling_db: -6.0, ..Default::default() });
    let mut buf = vec![0.9f32; delay + 16];
    chain.process_interleaved(&mut buf);
    assert!(buf.iter().all(|x| x.abs() <= db_to_lin(-6.0) as f32 + 1e-6));
}

#[test]
fn audio_unit_install_returns_previous_and_empty_slot_is_passthrough() {
    let mut chain = Chain::new(SR);
    let delay = chain.latency_samples() * 2;
    chain.apply(&EqSettings { effects: vec![au_spec(true)], limiter_ceiling_db: 20.0, ..Default::default() });
    let mut buf = vec![0.3f32; delay + 4];
    chain.process_interleaved(&mut buf);
    assert!(buf[delay..].iter().all(|x| (*x - 0.3).abs() < 1e-6));
    chain.install_processor(0, Some(Box::new(Gain(2.0))));
    let old = chain.install_processor(0, None);
    assert!(old.is_some());
    assert!(chain.install_processor(99, None).is_none());
}

#[test]
fn audio_unit_spec_json_and_param_editing() {
    let spec = EffectSpec::AudioUnit(AuSpec {
        enabled: true,
        name: "AULowpass".into(),
        subtype: "lpas".into(),
        manufacturer: "appl".into(),
        params: vec![AuParamValue { id: 0, name: "cutoff".into(), min: 10.0, max: 20000.0, value: 6900.0 }],
    });
    let s = EqSettings { effects: vec![spec.clone()], ..Default::default() };
    let back: EqSettings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back.effects[0], spec);
    let mut e = spec;
    e.set_param(0, 1.0e9);
    assert_eq!(e.params()[0].value, 20000.0);
    assert_eq!(e.params()[0].name, "cutoff");
    assert_eq!(e.name(), "AULowpass");
}

#[test]
fn ab_loudness_match_scales_bypassed_dry_to_processed_level() {
    let sr = 48_000.0;
    let mut c = Chain::new(sr);
    let mut s = EqSettings { preamp_db: -6.0, ..Default::default() };
    c.apply(&s);

    let sine = |len: usize| -> Vec<f32> {
        (0..len).flat_map(|i| {
            let v = 0.4 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr as f32).sin();
            [v, v]
        }).collect()
    };
    let rms = |b: &[f32]| -> f64 { (b.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / b.len() as f64).sqrt() };

    let mut wet = sine(24_000);
    c.process_interleaved(&mut wet);
    let wet_rms = rms(&wet[12_000..]);

    s.bypass = true;
    s.ab_loudness_match = true;
    c.apply(&s);
    let mut dry_matched = sine(24_000);
    c.process_interleaved(&mut dry_matched);
    let matched_rms = rms(&dry_matched[12_000..]);
    assert!((matched_rms - wet_rms).abs() / wet_rms < 0.08, "matched={matched_rms} vs wet={wet_rms}");
}

#[test]
fn aiff_irs_and_render_eq_ir_roundtrip() {
    // 1. Minimal 16-bit stereo AIFF (48 kHz = 0x400E BB80 0000 0000 0000 in 80-bit IEEE 754)
    let mut aiff = Vec::new();
    let comm_body_len = 18u32;
    let ssnd_body_len = 8 + 8u32; // offset(4) + blockSize(4) + 2 stereo 16-bit frames (8 bytes)
    let form_size = 4 + (8 + comm_body_len) + (8 + ssnd_body_len);
    aiff.extend_from_slice(b"FORM");
    aiff.extend_from_slice(&form_size.to_be_bytes());
    aiff.extend_from_slice(b"AIFF");
    aiff.extend_from_slice(b"COMM");
    aiff.extend_from_slice(&comm_body_len.to_be_bytes());
    aiff.extend_from_slice(&2i16.to_be_bytes()); // channels
    aiff.extend_from_slice(&2u32.to_be_bytes()); // frames
    aiff.extend_from_slice(&16i16.to_be_bytes()); // bits
    aiff.extend_from_slice(&[0x40, 0x0E, 0xBB, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]); // 48000.0 Hz
    aiff.extend_from_slice(b"SSND");
    aiff.extend_from_slice(&ssnd_body_len.to_be_bytes());
    aiff.extend_from_slice(&0u32.to_be_bytes()); // offset
    aiff.extend_from_slice(&0u32.to_be_bytes()); // blockSize
    aiff.extend_from_slice(&16384i16.to_be_bytes());
    aiff.extend_from_slice(&(-16384i16).to_be_bytes());
    aiff.extend_from_slice(&0i16.to_be_bytes());
    aiff.extend_from_slice(&0i16.to_be_bytes());

    let (ch, sr) = convolver::parse_ir_bytes(&aiff).unwrap();
    assert!((sr - 48_000.0).abs() < 0.1);
    assert_eq!(ch.len(), 2);
    assert!((ch[0][0] - 0.5).abs() < 1e-4 && (ch[1][0] + 0.5).abs() < 1e-4);

    // 2. Render EQ IR + encode_wav_f32 -> save as .irs and round-trip via load_ir
    let s = EqSettings {
        preamp_db: -6.0,
        bands: vec![BandParams::new(FilterType::Peak, 1000.0, 6.0, 1.0)],
        ..Default::default()
    };
    let ir_samples = convolver::render_eq_ir(&s, false, 48_000.0, 2048);
    assert_eq!(ir_samples.len(), 2048);
    let wav_bytes = convolver::encode_wav_f32(&ir_samples, 48_000);
    let tmp = std::env::temp_dir().join(format!("eqx-test-{}.irs", std::process::id()));
    std::fs::write(&tmp, &wav_bytes).unwrap();
    let loaded = convolver::load_ir(&tmp, 48_000.0).unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(loaded.frames, 2048);
    assert!((loaded.sample_rate - 48_000.0).abs() < 0.1);
    // DC sum of -6 dB preamp + 1 kHz peak should be ~ -6 dB = ~0.5012
    let dc: f32 = ir_samples.iter().map(|x| x[0]).sum();
    assert!((dc - 0.5012).abs() < 0.02, "dc={dc}");
}

#[test]
fn magic_boost_zero_amount_is_flat_across_crossovers() {
    for freq in [100.0, 250.0, 1000.0, 3500.0, 10_000.0] {
        let mut buf = sine_stereo(freq, 0.2, 0.2, 1.0);
        let before = tail_rms(&buf, 0);
        run_effect(EffectSpec::MagicBoost(MagicBoostParams { amount: 0.0, clarity: 0.0, ..Default::default() }), &mut buf);
        let diff_db = 20.0 * (tail_rms(&buf, 0) / before).log10();
        assert!(diff_db.abs() < 0.05, "MagicBoost @ {freq} Hz moved {diff_db:.3} dB");
    }
}

#[test]
fn crossfeed_preserves_high_frequency_level() {
    let mut buf = sine_stereo(8000.0, 0.3, -0.3, 1.0);
    let before = tail_rms(&buf, 0);
    run_effect(EffectSpec::Crossfeed(CrossfeedParams::default()), &mut buf);
    let diff_db = 20.0 * (tail_rms(&buf, 0) / before).log10();
    assert!(diff_db.abs() < 0.25, "Crossfeed @ 8 kHz moved {diff_db:.3} dB");
}

#[test]
fn tube_tone_preserves_treble_air() {
    let mut buf = sine_stereo(10_000.0, 0.05, 0.05, 1.0);
    let before = tail_rms(&buf, 0);
    run_effect(EffectSpec::Tube(TubeParams { drive: 0.38, mix: 0.55, bias: 0.68, tone: 0.65, ..Default::default() }), &mut buf);
    let diff_db = 20.0 * (tail_rms(&buf, 0) / before).log10();
    assert!(diff_db > -2.5, "Tube tone=0.65 rolled off 10 kHz by {diff_db:.2} dB");
}

#[test]
#[ignore]
fn measure_effects_pink_noise_spectrum_and_loudness() {
    use crate::loudness::LoudnessMeter;
    // Generate 3 seconds of stereo pink-ish noise (~-14 LUFS)
    let n = (SR * 3.0) as usize;
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    let mut next_white = || -> f64 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        ((seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let mut b0 = [0.0f64; 2];
    let mut b1 = [0.0f64; 2];
    let mut b2 = [0.0f64; 2];
    let mut pink = vec![0.0f32; n * 2];
    for i in 0..n {
        for ch in 0..2 {
            let w = next_white();
            b0[ch] = 0.99765 * b0[ch] + w * 0.0990460;
            b1[ch] = 0.96300 * b1[ch] + w * 0.2965164;
            b2[ch] = 0.57000 * b2[ch] + w * 1.0526913;
            let p = (b0[ch] + b1[ch] + b2[ch] + w * 0.1848) * 0.055;
            pink[i * 2 + ch] = p as f32;
        }
    }

    let band_energies = |buf: &[f32]| -> (Vec<f64>, f32) {
        let freqs = [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
        let mut meter = LoudnessMeter::new(SR);
        meter.push_interleaved(&buf[buf.len() / 3..]);
        let lufs = meter.reading().integrated_lufs;
        let out = freqs
            .iter()
            .map(|&f| {
                let c = Coeffs::design(&BandParams::new(FilterType::BandPass, f, 0.0, 1.41), SR);
                let mut st = BiquadState::default();
                let mut sum = 0.0f64;
                let start = buf.len() / 3;
                for frame in buf[start..].as_chunks::<2>().0 {
                    let y = st.process(&c, frame[0]) as f64;
                    sum += y * y;
                }
                10.0 * (sum / ((buf.len() - start) / 2) as f64).max(1e-18).log10()
            })
            .collect();
        (out, lufs)
    };

    let (base_bands, base_lufs) = band_energies(&pink);
    let cases: Vec<(&str, Vec<EffectSpec>)> = vec![
        ("MagicBoost (default)", vec![EffectSpec::MagicBoost(MagicBoostParams::default())]),
        ("BassEnhancer (default)", vec![EffectSpec::BassEnhancer(BassParams::default())]),
        ("Exciter (default)", vec![EffectSpec::Exciter(ExciterParams::default())]),
        ("Tube (Warm analog)", vec![EffectSpec::Tube(TubeParams { drive: 0.38, mix: 0.55, bias: 0.68, tone: 0.65, ..Default::default() })]),
        ("Crossfeed (default)", vec![EffectSpec::Crossfeed(CrossfeedParams::default())]),
        ("Loudness (default)", vec![EffectSpec::Loudness(LoudnessParams::default())]),
        (
            "Small speakers (combo)",
            vec![
                EffectSpec::MagicBoost(MagicBoostParams { amount: 0.55, clarity: 0.40, low_xover: 280.0, high_xover: 3500.0, ..Default::default() }),
                EffectSpec::BassEnhancer(BassParams { freq: 120.0, amount: 0.60, harmonics: 0.65, character: 0.70, floor_hz: 75.0, floor_active: true, ceiling_hz: 550.0, ..Default::default() }),
            ],
        ),
        (
            "Punch & sparkle (combo)",
            vec![
                EffectSpec::BassEnhancer(BassParams { freq: 65.0, amount: 0.50, harmonics: 0.50, character: 0.78, floor_hz: 28.0, floor_active: true, ceiling_hz: 360.0, ..Default::default() }),
                EffectSpec::Exciter(ExciterParams { freq: 8000.0, amount: 0.25, harmonics: 0.35, blend: 0.80, ..Default::default() }),
            ],
        ),
    ];

    eprintln!("\nBand delta (dB) vs dry pink noise ({base_lufs:.1} LUFS):");
    eprintln!("{:<25} | {:>5} | {:>5} | {:>5} | {:>5} | {:>5} | {:>5} | {:>5} | {:>5} | {:>5} | {:>6} | {:>5}", "Effect", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k", "dLUFS", "GR");
    for (name, fx) in cases {
        let mut chain = Chain::new(SR);
        chain.apply(&EqSettings { effects: fx, ..Default::default() });
        let mut buf = pink.clone();
        chain.process_interleaved(&mut buf);
        let gr = chain.take_limiter_gr_db();
        let (bands, lufs) = band_energies(&buf);
        let d: Vec<f64> = bands.iter().zip(&base_bands).map(|(a, b)| a - b).collect();
        eprintln!(
            "{:<25} | {:+5.1} | {:+5.1} | {:+5.1} | {:+5.1} | {:+5.1} | {:+5.1} | {:+5.1} | {:+5.1} | {:+5.1} | {:+6.1} | {:5.1}",
            name, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7], d[8], lufs - base_lufs, gr
        );
    }
}

#[test]
fn crossfeed_with_zero_delay_feeds_across_immediately() {
    let mut st = EffectState::new(&EffectSpec::Crossfeed(CrossfeedParams { delay_ms: 0.0, ..Default::default() }), SR);
    let out: Vec<f32> = (0..300).map(|i| st.process(0.0, if i == 0 { 1.0 } else { 0.0 }).0).collect();
    assert!(out[0] > 0.01, "cross path silent at sample 0: {}", out[0]);
    assert!(out[256].abs() < out[0] * 0.01, "late echo at 256: {} vs {}", out[256], out[0]);
}

fn crossfeed_response_db(p: CrossfeedParams) -> Vec<(f64, f64, f64)> {
    let n = 1 << 15;
    let impulse = |l: f32, r: f32| {
        let mut st = EffectState::new(&EffectSpec::Crossfeed(p), SR);
        (0..n).map(|i| if i == 0 { st.process(l, r) } else { st.process(0.0, 0.0) }).collect::<Vec<_>>()
    };
    let power = |h: &[(f32, f32)], ch: usize, f: f64| {
        let w = 2.0 * std::f64::consts::PI * f / SR;
        let (re, im) = h.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, s)| {
            let x = if ch == 0 { s.0 } else { s.1 } as f64;
            (re + x * (w * i as f64).cos(), im - x * (w * i as f64).sin())
        });
        re * re + im * im
    };
    let mono = impulse(1.0, 1.0);
    let panned = impulse(1.0, 0.0);
    (0..=60)
        .map(|k| {
            let f = 20.0 * 1000f64.powf(k as f64 / 60.0);
            (f, 10.0 * power(&mono, 0, f).log10(), 10.0 * (power(&panned, 0, f) + power(&panned, 1, f)).log10())
        })
        .collect()
}

#[test]
fn crossfeed_mono_and_hard_panned_power_stay_flat() {
    let cases = [
        ("default", CrossfeedParams::default(), 1.5),
        ("max feed", CrossfeedParams { level_db: 0.0, ..Default::default() }, 1.55),
        ("min feed", CrossfeedParams { level_db: -20.0, ..Default::default() }, 1.5),
        ("low cutoff", CrossfeedParams { level_db: 0.0, cutoff: 200.0, ..Default::default() }, 1.55),
    ];
    for (name, p, tol) in cases {
        for (f, mono, power) in crossfeed_response_db(p) {
            assert!(mono.abs() <= tol, "{name}: mono {mono:.2} dB at {f:.0} Hz");
            assert!(power.abs() <= tol, "{name}: hard-panned power {power:.2} dB at {f:.0} Hz");
        }
    }
}

#[test]
fn compressor_rms_toggle_does_not_step_the_gain() {
    let mut chain = Chain::new(SR);
    let base = CompressorParams { threshold_db: -40.0, ratio: 4.0, ..Default::default() };
    let settings = |rms_mode| EqSettings { effects: vec![EffectSpec::Compressor(CompressorParams { rms_mode, ..base })], limiter_ceiling_db: 20.0, ..Default::default() };
    let input = sine_stereo(1000.0, 0.2, 0.2, 1.0);
    let half = input.len() / 2;
    let mut out = input.clone();
    chain.apply(&settings(false));
    chain.process_interleaved(&mut out[..half]);
    chain.apply(&settings(true));
    chain.process_interleaved(&mut out[half..]);
    let lat = chain.latency_samples();
    let fi = input.as_chunks::<2>().0;
    let fo = out.as_chunks::<2>().0;
    let toggle = half / 2;
    let gains: Vec<f64> = (toggle - 2000..toggle + 4000)
        .filter(|&i| fi[i][0].abs() > 0.1)
        .map(|i| 20.0 * ((fo[i + lat][0] / fi[i][0]).abs() as f64).log10())
        .collect();
    let worst = gains.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
    assert!(worst < 1.0, "gain stepped {worst:.2} dB at the RMS toggle");
}

#[test]
fn autogain_does_not_overshoot_when_loudness_jumps() {
    let quiet = sine_stereo(1000.0, 0.02, 0.02, 10.0);
    let loud = sine_stereo(1000.0, 0.5, 0.5, 1.0);
    let jump = quiet.len() / 2;
    let mut buf = [quiet, loud].concat();
    run_effect(EffectSpec::AutoGain(AutoGainParams::default()), &mut buf);
    let lat = Chain::new(SR).latency_samples();
    let f = buf.as_chunks::<2>().0;
    let before = f[jump - 4800..jump].iter().map(|s| s[0].abs()).fold(0.0, f32::max);
    assert!(before > 0.02 * 2.5, "quiet tone not boosted: {before}");
    let after = f[jump + lat + (0.02 * SR) as usize..].iter().map(|s| s[0].abs().max(s[1].abs())).fold(0.0, f32::max);
    assert!(after <= 1.0 + 1e-6, "output peak {after} after the jump");
}

#[test]
fn autogain_holds_its_gain_through_silence() {
    let tone = sine_stereo(1000.0, 0.25, 0.25, 5.0);
    let gap = vec![0.0f32; (2.0 * SR) as usize * 2];
    let mut buf = [tone.clone(), gap.clone(), tone].concat();
    run_effect(EffectSpec::AutoGain(AutoGainParams::default()), &mut buf);
    let lat = Chain::new(SR).latency_samples();
    let f = buf.as_chunks::<2>().0;
    let peak = |r: std::ops::Range<usize>| f[r].iter().map(|s| s[0].abs()).fold(0.0, f32::max);
    let end = (5.0 * SR) as usize + lat;
    let restart = end + gap.len() / 2;
    let ms = |t: f64| (t * SR) as usize;
    let drift = 20.0 * (peak(restart + ms(0.05)..restart + ms(0.15)) / peak(end - ms(0.1)..end)).log10();
    assert!(drift.abs() < 1.0, "gain drifted {drift:.2} dB across 2 s of silence");
}

fn delay_sweep_steps(spec: impl Fn(f64) -> EffectSpec, values: &[f64]) -> (f32, f32) {
    let natural = values
        .iter()
        .map(|&v| {
            let mut buf = sine_stereo(1000.0, 0.5, 0.3, 0.2);
            let mut chain = Chain::new(SR);
            chain.apply(&EqSettings { effects: vec![spec(v)], limiter_ceiling_db: 20.0, ..Default::default() });
            chain.process_interleaved(&mut buf);
            max_step(&buf, 4800..9600)
        })
        .fold(0.0, f32::max);
    let mut buf = sine_stereo(1000.0, 0.5, 0.3, 0.1 * values.len() as f64);
    let mut chain = Chain::new(SR);
    for (i, block) in buf.chunks_mut(9600).enumerate() {
        chain.apply(&EqSettings { effects: vec![spec(values[i % values.len()])], limiter_ceiling_db: 20.0, ..Default::default() });
        chain.process_interleaved(block);
    }
    (max_step(&buf, 2400..buf.len() / 2), natural)
}

#[test]
fn delay_changes_glide_without_clicks() {
    let (swept, natural) = delay_sweep_steps(|v| EffectSpec::StereoUtil(StereoUtilParams { delay_l_ms: v, delay_r_ms: 20.0 - v, ..Default::default() }), &[0.0, 20.0, 3.0, 12.5, 0.0, 7.3]);
    assert!(swept <= natural * 1.5, "StereoUtil step {swept} vs natural {natural}");
    let (swept, natural) = delay_sweep_steps(|v| EffectSpec::Crossfeed(CrossfeedParams { level_db: 0.0, cutoff: 2000.0, delay_ms: v, ..Default::default() }), &[0.0, 1.0, 0.2, 0.8, 0.0]);
    assert!(swept <= natural * 1.5, "Crossfeed step {swept} vs natural {natural}");
}

#[test]
fn tube_dc_blocker_corner_is_sample_rate_independent() {
    let level = |sr: f64| {
        let mut st = EffectState::new(&EffectSpec::Tube(TubeParams { drive: 0.0, mix: 1.0, bias: 0.0, tone: 1.0, ..Default::default() }), sr);
        let n = (2.0 * sr) as usize;
        let out: Vec<f64> = (0..n)
            .map(|i| {
                let x = 0.1 * (2.0 * std::f64::consts::PI * 20.0 * i as f64 / sr).sin() as f32;
                st.process(x, x).0 as f64
            })
            .collect();
        let tail = &out[n / 2..];
        20.0 * ((tail.iter().map(|x| x * x).sum::<f64>() / tail.len() as f64).sqrt() / (0.1 / 2f64.sqrt())).log10()
    };
    let (a, b) = (level(44_100.0), level(192_000.0));
    assert!(a > -1.0 && (a - b).abs() < 0.2, "20 Hz through tube: {a:.2} dB at 44.1k, {b:.2} dB at 192k");
}




#[test]
fn auto_preamp_catches_narrow_boosts_and_does_not_sum_one_channel_bands() {
    for q in [10.0, 20.0] {
        let s = EqSettings { bands: vec![BandParams::new(FilterType::Peak, 1000.0, 12.0, q)], auto_preamp: true, ..Default::default() };
        let eff = s.effective_preamp_db(SR);
        assert!((eff + 12.0).abs() < 0.1, "Q {q}: preamp {eff}");
    }
    let one_side = |channel| BandParams { channel, ..BandParams::new(FilterType::Peak, 1000.0, 6.0, 1.0) };
    let s = EqSettings { bands: vec![one_side(ChannelMode::Left), one_side(ChannelMode::Right)], auto_preamp: true, ..Default::default() };
    let eff = s.effective_preamp_db(SR);
    assert!((eff + 6.0).abs() < 0.1, "preamp {eff}");
}

#[test]
fn ab_loudness_match_is_unity_for_identical_quiet_signals() {
    let flat = EqSettings { limiter_ceiling_db: 20.0, ..Default::default() };
    let matched = EqSettings { bypass: true, ab_loudness_match: true, ..flat.clone() };
    let amp = 10f32.powf(-70.0 / 20.0);
    let tone = |n: usize| -> Vec<f32> { (0..n).flat_map(|i| [amp * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / SR as f32).sin(); 2]).collect() };
    let mut chain = Chain::new(SR);
    chain.apply(&flat);
    let mut warm = tone(SR as usize * 3);
    chain.process_interleaved(&mut warm);
    chain.apply(&matched);
    let mut out = tone(SR as usize * 2);
    chain.process_interleaved(&mut out);
    let rms = |v: &[f32]| (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
    let tail = SR as usize;
    let gain_db = 20.0 * (rms(&out[tail..]) / rms(&tone(SR as usize * 2)[tail..])).log10();
    assert!(gain_db.abs() < 0.05, "match gain {gain_db} dB");
}

#[test]
fn limiter_holds_true_peak_of_fs_over_4_sine_at_45_degrees() {
    let mut chain = Chain::new(SR);
    chain.apply(&EqSettings { limiter_ceiling_db: -1.0, ..Default::default() });
    let mut buf: Vec<f32> = (0..SR as usize).flat_map(|i| [(std::f64::consts::FRAC_PI_2 * i as f64 + std::f64::consts::FRAC_PI_4).sin() as f32; 2]).collect();
    chain.process_interleaved(&mut buf);
    let mut up = crate::oversample::Upsampler4x::new();
    let tp = buf.chunks(2).skip(SR as usize / 2).flat_map(|f| up.upsample(f[0])).fold(0f32, |m, x| m.max(x.abs()));
    let dbtp = 20.0 * tp.log10();
    assert!(dbtp <= -0.9, "true peak {dbtp} dBTP");
}
