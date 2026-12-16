// C shim over the vendored open-source ooz library (GPLv3, see third_party/ooz).
#include "stdafx.h"
#include "compress.h"
#include <vector>

// Lexically hidden inside global namespace. the ooz C++ exports have C++ mangling unless extern "C".
extern "C" int Ooz_Decompress(uint8_t const* src_buf, int src_len, uint8_t* dst, size_t dst_size);

extern "C" int poe2mm_ooz_decompress(const uint8_t* src, int src_len, uint8_t* dst, size_t dst_size) {
    if (src_len <= 0) return -1;
    return Ooz_Decompress(src, src_len, dst, dst_size);
}

// codec_id: 8=kraken 9=mermaid 11=selkie 12=hydra 13=leviathan; level -4..10
extern "C" int poe2mm_ooz_compress(int codec_id, const uint8_t* src, int src_len, uint8_t* dst, int level) {
    if (src_len <= 0) return -1;
    return CompressBlock(codec_id, const_cast<uint8_t*>(src), dst, src_len, level, nullptr,
                         const_cast<uint8_t*>(src), nullptr);
}

// Size bound (Oodle's formula): size + 274 * ceil(size / 0x40000)
extern "C" int poe2mm_ooz_compress_bound(int size) {
    if (size <= 0) return 0;
    return size + 274 * ((size + 0x3FFFF) / 0x40000) + 64;
}
