//! What whoever uses this crate knows better than the crate.
//!
//! LANlah added this file, see `vendor/README.md` in its repository.

use alloc::vec::Vec;
use core::slice;
use std::sync::OnceLock;

use windows::Win32::Graphics::Dxgi::IDXGIAdapter3;

/// A shader, the way it is handed to the compiler.
#[derive(Clone, Copy, Debug)]
pub struct Shader<'a> {
    pub source: &'a str,
    pub entry_point: &'a str,
    /// Such as `vs_5_1`.
    pub profile: &'a str,
}

/// Answers questions before something slow is done.
#[derive(Clone, Copy, Debug)]
pub struct Hints {
    /// Whether an adapter should be opened at all, given its LUID. That wakes its card.
    pub is_wanted: fn(i64) -> bool,
    /// What a shader was compiled to earlier.
    pub compiled: fn(&Shader<'_>) -> Option<Vec<u8>>,
    /// Hears about every shader that had to be compiled, and what it was compiled to.
    pub missed: fn(&Shader<'_>, &[u8]),
}

static HINTS: OnceLock<Hints> = OnceLock::new();

/// Gives the answers. Only the first ones count.
pub fn give(hints: Hints) {
    drop(HINTS.set(hints));
}

pub(super) fn is_wanted(adapter: &IDXGIAdapter3) -> bool {
    HINTS.get().is_none_or(|hints| {
        let Ok(about) = (unsafe { adapter.GetDesc1() }) else {
            return true;
        };
        let luid = about.AdapterLuid;
        (hints.is_wanted)((i64::from(luid.HighPart) << 32) | i64::from(luid.LowPart))
    })
}

pub(super) fn compiled(shader: &Shader<'_>) -> Option<super::CompiledShader> {
    let bytecode = (HINTS.get()?.compiled)(shader)?;
    Some(super::CompiledShader::Precompiled(bytecode))
}

pub(super) fn missed(shader: &Shader<'_>, compiled: &super::CompiledShader) {
    if let Some(hints) = HINTS.get() {
        let bytecode = compiled.create_native_shader();
        // SAFETY: `compiled` owns this memory, and outlives the call.
        let bytecode = unsafe {
            slice::from_raw_parts(bytecode.pShaderBytecode.cast(), bytecode.BytecodeLength)
        };
        (hints.missed)(shader, bytecode);
    }
}
