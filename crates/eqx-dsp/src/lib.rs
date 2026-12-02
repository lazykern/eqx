pub mod biquad;
pub mod chain;
pub mod convolver;
pub mod graphic;
pub mod loudness;
mod denormal;
mod oversample;
pub mod effects;
pub mod spectrum;
pub mod update;

pub use biquad::{BandParams, BandRole, BiquadState, ChannelMode, Coeffs, FilterType};
pub use effects::{
    AuParamValue, AuSpec, AutoGainParams, BassParams, BlockProcessor, CompressorParams, ConvolverParams, CrossfeedParams, DeEsserParams, EffectSpec,
    EffectState, ExciterParams, LoudnessParams, MAX_AUS, MAX_EFFECTS, MagicBoostParams, ParamInfo, ReverbParams, StereoUtilParams, TubeParams,
    WidenerParams,
};
pub use chain::{balance_gains, db_to_lin, Chain, Correction, CorrectionAdjust, EqSettings, Limiter, BASS_RANGE, MAX_BANDS, MAX_CORRECTION_BANDS, STRENGTH_RANGE, TILT_RANGE};
pub use update::{ChainUpdate, UpdateBuilder};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod rt_tests;
