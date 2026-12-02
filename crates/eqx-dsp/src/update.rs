use crate::chain::{EqSettings, GRAVEYARD};
use crate::effects::{EffectState, MAX_EFFECTS};

/// A settings snapshot ready for `Chain::apply_update` on the audio thread. Everything that
/// allocates is done when it is built: one prebuilt state per effect (used only where the chain
/// needs a new one), the preamp, and an empty graveyard the chain swaps its retired states into.
/// Send it back to the builder off the audio thread to free them.
pub struct ChainUpdate {
    pub(crate) settings: EqSettings,
    pub(crate) preamp_db: f64,
    pub(crate) prebuilt: Vec<(usize, Option<EffectState>)>,
    pub(crate) retired: Vec<EffectState>,
}

impl ChainUpdate {
    pub fn settings(&self) -> &EqSettings {
        &self.settings
    }
}

/// Builds `ChainUpdate`s for one chain sample rate and recycles returned ones, reusing their
/// unused prebuilt states and graveyards so steady parameter changes rebuild nothing heavy.
pub struct UpdateBuilder {
    sample_rate: f64,
    spare: Vec<EffectState>,
    graveyards: Vec<Vec<EffectState>>,
}

impl UpdateBuilder {
    pub fn new(sample_rate: f64) -> Self {
        Self { sample_rate, spare: Vec::new(), graveyards: Vec::new() }
    }

    pub fn build(&mut self, mut settings: EqSettings) -> Box<ChainUpdate> {
        let sr = self.sample_rate;
        let bypass = std::mem::replace(&mut settings.bypass, false);
        let preamp_db = settings.effective_preamp_db(sr);
        settings.bypass = bypass;
        let prebuilt = settings
            .effects
            .iter()
            .take(MAX_EFFECTS)
            .enumerate()
            .map(|(i, spec)| {
                let st = match self.spare.iter_mut().position(|st| st.update(spec, sr)) {
                    Some(k) => self.spare.swap_remove(k),
                    None => EffectState::new(spec, sr),
                };
                (i, Some(st))
            })
            .collect();
        self.spare.clear();
        let retired = self.graveyards.pop().unwrap_or_else(|| Vec::with_capacity(GRAVEYARD));
        Box::new(ChainUpdate { settings, preamp_db, prebuilt, retired })
    }

    pub fn recycle(&mut self, mut u: Box<ChainUpdate>) {
        self.spare.extend(u.prebuilt.drain(..).filter_map(|(_, st)| st));
        u.retired.clear();
        if self.graveyards.len() < 2 && u.retired.capacity() >= GRAVEYARD {
            self.graveyards.push(std::mem::take(&mut u.retired));
        }
    }
}
