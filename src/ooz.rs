//! Safe wrappers around the vendored open-source Oodle (ooz) codec.
//!
//! The vendored implementation (third_party/ooz, GPLv3) provides:
//!  * decompression for Kraken / Mermaid / Selkie / Hydra (LZNA/Bitknit) / Leviathan
//!  * compression for Kraken / Mermaid / Selkie / Leviathan

use anyhow::{bail, Result};

unsafe extern "C" {
    fn poe2mm_ooz_decompress(src: *const u8, src_len: i32, dst: *mut u8, dst_size: usize) -> i32;
    fn poe2mm_ooz_compress(
        codec: i32,
        src: *const u8,
        src_len: i32,
        dst: *mut u8,
        level: i32,
    ) -> i32;
    fn poe2mm_ooz_compress_bound(size: i32) -> i32;
}

pub const CODEC_KRAKEN: i32 = 8;
pub const CODEC_MERMAID: i32 = 9;
pub const CODEC_SELKIE: i32 = 11;
pub const CODEC_HYDRA: i32 = 12;
pub const CODEC_LEVIATHAN: i32 = 13;

/// Decompress one Oodle block into `dst`. The decoded size must equal `dst.len()`.
pub fn decompress(src: &[u8], dst: &mut [u8]) -> Result<()> {
    if src.is_empty() {
        bail!("empty compressed block");
    }
    // The ooz decoder may write up to 64 bytes past the end of the destination
    // buffer, so always hand it a scratch buffer with slack.
    let mut scratch = vec![0u8; dst.len() + 64];
    let n = unsafe {
        poe2mm_ooz_decompress(
            src.as_ptr(),
            src.len() as i32,
            scratch.as_mut_ptr(),
            dst.len(),
        )
    };
    if n != dst.len() as i32 {
        bail!(
            "oodle decompress failed: got {n}, expected {} (codec block {} bytes)",
            dst.len(),
            src.len()
        );
    }
    dst.copy_from_slice(&scratch[..dst.len()]);
    Ok(())
}

/// Upper bound on compressed size for `size` uncompressed bytes.
pub fn compress_bound(size: usize) -> usize {
    unsafe { poe2mm_ooz_compress_bound(size as i32) as usize }
}

/// Compress one block (at most 256 KiB) with the given codec and level.
pub fn compress(codec: i32, src: &[u8], level: i32) -> Result<Vec<u8>> {
    if src.is_empty() {
        bail!("refusing to compress empty block");
    }
    let bound = compress_bound(src.len());
    let mut dst = vec![0u8; bound];
    let n = unsafe {
        poe2mm_ooz_compress(codec, src.as_ptr(), src.len() as i32, dst.as_mut_ptr(), level)
    };
    if n <= 0 || n as usize > bound {
        bail!("oodle compress failed (codec {codec}, level {level}, {n})");
    }
    dst.truncate(n as usize);
    Ok(dst)
}
