//! Turns shaders into something for the graphics adapter.

use std::ffi::CStr;
use std::slice;
use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::core::PCSTR;

use crate::codec::VideoError;

/// A shader: a text, and the function in it that is wanted.
type Name = (&'static str, &'static CStr);

/// Those that were compiled already. That takes a few milliseconds, and all adapters and sizes need
/// the same ones.
static KNOWN: Mutex<Vec<(Name, Arc<[u8]>)>> = Mutex::new(Vec::new());

pub(super) fn missing() -> VideoError {
    VideoError::Broken("the graphics adapter has given nothing".to_owned())
}

/// Compiles a shader of a `kind`, such as `ps_4_0`.
pub(super) fn compile(shader: Name, kind: &CStr) -> Result<Arc<[u8]>, VideoError> {
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, code)) = known.iter().find(|(name, _)| *name == shader) {
        return Ok(Arc::clone(code));
    }
    let (source, name) = shader;
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: All pointers lead to values that outlive the calls, and what comes
    // back says how long it is.
    let code: Arc<[u8]> = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            None,
            None,
            None,
            PCSTR(name.as_ptr().cast()),
            PCSTR(kind.as_ptr().cast()),
            0,
            0,
            &raw mut code,
            None,
        )?;
        let code = code.ok_or_else(missing)?;
        let start = code.GetBufferPointer().cast::<u8>();
        slice::from_raw_parts(start, code.GetBufferSize()).into()
    };
    known.push((shader, Arc::clone(&code)));
    Ok(code)
}
