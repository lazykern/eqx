/// Enables flush-to-zero (and denormals-are-zero on x86) for the current thread until dropped,
/// so decaying filter and reverb tails never fall into slow subnormal arithmetic.
pub struct FlushDenormals {
    saved: u64,
}

impl FlushDenormals {
    #[inline]
    pub fn new() -> Self {
        Self { saved: unsafe { enable() } }
    }
}

impl Default for FlushDenormals {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for FlushDenormals {
    #[inline]
    fn drop(&mut self) {
        unsafe { restore(self.saved) }
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn enable() -> u64 {
    let fpcr: u64;
    unsafe {
        core::arch::asm!("mrs {}, fpcr", out(reg) fpcr, options(nomem, nostack, preserves_flags));
        core::arch::asm!("msr fpcr, {}", in(reg) fpcr | (1 << 24), options(nomem, nostack, preserves_flags));
    }
    fpcr
}

#[cfg(target_arch = "aarch64")]
unsafe fn restore(fpcr: u64) {
    unsafe { core::arch::asm!("msr fpcr, {}", in(reg) fpcr, options(nomem, nostack, preserves_flags)) }
}

#[cfg(target_arch = "x86_64")]
unsafe fn enable() -> u64 {
    let mut csr: u32 = 0;
    unsafe {
        core::arch::asm!("stmxcsr [{}]", in(reg) &mut csr, options(nostack, preserves_flags));
        let flushed = csr | 0x8040;
        core::arch::asm!("ldmxcsr [{}]", in(reg) &flushed, options(nostack, preserves_flags, readonly));
    }
    csr as u64
}

#[cfg(target_arch = "x86_64")]
unsafe fn restore(csr: u64) {
    let csr = csr as u32;
    unsafe { core::arch::asm!("ldmxcsr [{}]", in(reg) &csr, options(nostack, preserves_flags, readonly)) }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
unsafe fn enable() -> u64 {
    0
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
unsafe fn restore(_: u64) {}
