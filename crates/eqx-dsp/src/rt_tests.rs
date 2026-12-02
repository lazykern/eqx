use std::sync::Arc;

use crate::convolver::{PreparedIr, prepare_ir_channels};
use crate::effects::*;
use crate::tests::heap_events;
use crate::{BandParams, Chain, EqSettings, FilterType, UpdateBuilder};

const SR: f64 = 48_000.0;

fn ir(name: &str, len: usize) -> Arc<PreparedIr> {
    let mut h = vec![0.0f32; len];
    h[0] = 0.8;
    h[len - 1] = 0.1;
    prepare_ir_channels(name, &[h], SR).unwrap()
}

fn conv(ir: &Arc<PreparedIr>, enabled: bool) -> EffectSpec {
    EffectSpec::Convolver(ConvolverParams { enabled, ir_path: ir.path.clone(), prepared: Some(Arc::clone(ir)), ..Default::default() })
}

fn settings(effects: Vec<EffectSpec>) -> EqSettings {
    EqSettings { bands: vec![BandParams::new(FilterType::Peak, 1000.0, 3.0, 1.0)], auto_preamp: true, effects, ..Default::default() }
}

struct Rig {
    chain: Chain,
    builder: UpdateBuilder,
    block: Vec<f32>,
    seed: u32,
}

impl Rig {
    fn new() -> Self {
        let mut r = Self { chain: Chain::new(SR), builder: UpdateBuilder::new(SR), block: vec![0.0; 1024], seed: 1 };
        r.run(4);
        r
    }

    fn fill(&mut self) {
        for v in self.block.iter_mut() {
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *v = ((self.seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.5;
        }
    }

    fn run(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.fill();
            self.chain.process_interleaved(&mut self.block);
        }
    }

    /// Applies each settings snapshot as the audio thread would, processing `blocks` blocks
    /// after each, and returns the heap events that happened on this (the "audio") thread.
    fn step(&mut self, snapshots: Vec<EqSettings>, blocks: usize) -> usize {
        let mut updates: Vec<_> = snapshots.into_iter().map(|s| self.builder.build(s)).collect();
        let n = heap_events(|| {
            for u in updates.iter_mut() {
                self.chain.apply_update(u);
                self.run(blocks);
            }
        });
        for u in updates {
            self.builder.recycle(u);
        }
        n
    }
}

#[test]
fn effect_changes_never_allocate_or_free_on_the_audio_thread() {
    let a = ir("a", 48_000);
    let b = ir("b", 24_000);
    let exciter = EffectSpec::Exciter(ExciterParams::default());
    let tube = EffectSpec::Tube(TubeParams::default());
    let reverb = EffectSpec::Reverb(ReverbParams::default());
    let util = EffectSpec::StereoUtil(StereoUtilParams::default());
    let mut rig = Rig::new();
    let steps: Vec<(&str, Vec<EqSettings>, usize)> = vec![
        ("insert reverb", vec![settings(vec![reverb.clone()])], 20),
        ("kind change, then again before it resolves", vec![settings(vec![util.clone()]), settings(vec![conv(&a, true)])], 1),
        ("settle", vec![settings(vec![conv(&a, true)])], 20),
        ("ir change", vec![settings(vec![conv(&b, true)])], 20),
        ("disable", vec![settings(vec![conv(&b, false)])], 20),
        ("silent re-enable", vec![settings(vec![conv(&b, true)])], 20),
        ("three oversampled effects fall back to 1x", vec![settings(vec![exciter.clone(), tube.clone(), exciter.clone(), conv(&b, true)])], 20),
        ("removal promotes the fallback", vec![settings(vec![tube.clone(), exciter.clone()])], 20),
        ("every kind", vec![settings(
            ["Compressor", "BassEnhancer", "Crossfeed", "Widener", "Exciter", "Loudness", "MagicBoost", "DeEsser", "Reverb", "AutoGain", "StereoUtil"]
                .iter()
                .map(|k| EffectSpec::default_for(k).unwrap())
                .chain([conv(&a, true)])
                .collect(),
        )], 20),
        ("effects bypass", vec![EqSettings { effects_bypass: true, ..settings(vec![reverb.clone(), conv(&a, true)]) }], 20),
        ("bypass off again", vec![settings(vec![reverb.clone(), conv(&a, true)])], 20),
        ("remove all", vec![settings(vec![])], 20),
    ];
    for (name, snapshots, blocks) in steps {
        assert_eq!(rig.step(snapshots, blocks), 0, "{name}");
    }
}

#[test]
fn nan_recovery_resets_state_without_heap_traffic() {
    let a = ir("a", 9_000);
    let mut rig = Rig::new();
    let s = settings(
        ["Compressor", "BassEnhancer", "Crossfeed", "Widener", "Exciter", "Tube", "Exciter", "Loudness", "MagicBoost", "DeEsser", "Reverb", "AutoGain", "StereoUtil"]
            .iter()
            .map(|k| EffectSpec::default_for(k).unwrap())
            .chain([conv(&a, true)])
            .collect(),
    );
    assert_eq!(rig.step(vec![s], 20), 0);
    let n = heap_events(|| {
        rig.fill();
        rig.block[10] = f32::NAN;
        rig.chain.process_interleaved(&mut rig.block);
        rig.run(20);
    });
    assert_eq!(n, 0);
    assert!(rig.chain.recoveries().is_some());
    rig.fill();
    rig.chain.process_interleaved(&mut rig.block);
    assert!(rig.block.iter().all(|v| v.is_finite()));
    assert!(rig.block.iter().any(|v| v.abs() > 1e-3), "chain recovered from NaN");
}

#[test]
fn prebuilt_preamp_matches_the_inline_sweep() {
    let mut s = settings(vec![]);
    s.bands.push(BandParams::new(FilterType::LowShelf, 80.0, 6.0, 0.7));
    let mut inline = Chain::new(SR);
    inline.apply(&s);
    let mut queued = Chain::new(SR);
    queued.apply_update(&mut UpdateBuilder::new(SR).build(EqSettings { bypass: true, ..s.clone() }));
    queued.apply_update(&mut UpdateBuilder::new(SR).build(s));
    assert!((inline.target_preamp() - queued.target_preamp()).abs() < 1e-6);
    assert!(inline.target_preamp() < 1.0);
}
