// Disposable QR worker only. No strings or camera data leave this module
// except a single, exact-length byte payload for the Rust credential parser.
#include "ReadBarcode.h"
#include <algorithm>
#include <cstdint>

namespace {
constexpr int maxPixels = 921600;
uint8_t frame[maxPixels * 4];
uint8_t payload[73];
}

extern "C" uint8_t* frame_buffer() { return frame; }

// 0 requests a later frame. Any error or ambiguity ends the scan.
extern "C" int decode_frame(int width, int height, int length) {
    using namespace ZXing;
    if (width <= 0 || height <= 0 || width > 1280 || height > 1280 ||
        width * height > maxPixels || length != width * height * 4)
        return -1;

    const auto options = ReaderOptions()
        .formats(BarcodeFormat::QRCode)
        .maxNumberOfSymbols(2).returnErrors(true)
        .tryHarder(false).tryRotate(false).tryInvert(false)
        .tryDownscale(false).tryDenoise(false);
    const auto results = ReadBarcodes({frame, width, height, ImageFormat::RGBA}, options);
    if (results.empty())
        return 0;
    const auto& code = results.front();
    // Include other QR variants in detection so a second code cannot be
    // silently selected away. ]Q1 identifies a plain Model 2 QR.
    if (results.size() != 1 || !code.isValid() || code.format() != BarcodeFormat::QRCode ||
        code.symbologyIdentifier() != "]Q1" || code.hasECI() || code.isPartOfSequence() ||
        code.bytes().size() != sizeof(payload))
        return -1;
    std::copy(code.bytes().begin(), code.bytes().end(), payload);
    return static_cast<int>(reinterpret_cast<uintptr_t>(payload));
}
