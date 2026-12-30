// Test-only worker. Generate synthetic frames locally and report aggregate results.
const ready = ZXingWASM.prepareZXingModule({
    overrides: {locateFile: () => "/reader.wasm"},
    fireImmediately: true,
});
ready.then(() => postMessage("ready"));

onmessage = async ({data: {width, height, count, symbols}}) => {
    const module = await ready;
    const frame = new ImageData(width, height);
    frame.data.fill(255);
    const scale = 6;
    const side = 45 * scale;
    let state = 17;
    for (let y = 0; y < height; ++y) {
        for (let x = 0; x < width; ++x) {
            let dark = false;
            if (count === -1) {
                state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
                dark = state > 0x7fffffff;
            }
            for (let i = 0; i < count; ++i) {
                const col = Math.floor((x - width * (i + 1) / (count + 1) + side / 2) / scale);
                const row = Math.floor((y - height / 2 + side / 2) / scale);
                dark ||= symbols[i][row]?.[col];
            }
            if (dark) frame.data.fill(0, (y * width + x) * 4, (y * width + x) * 4 + 3);
        }
    }

    const start = performance.now();
    const results = await ZXingWASM.readBarcodes(frame, {
        formats: ["QRCode"], maxNumberOfSymbols: 2, tryHarder: false,
        tryRotate: false, tryInvert: false, tryDownscale: false, tryDenoise: false,
    });
    const ms = performance.now() - start;
    results.sort((a, b) => a.bytes[4] - b.bytes[4]);
    const exact = results.every(({bytes, sequenceSize}, i) => {
        const sample = "MG1-" + Array(14).fill(i === 0 ? "AAAA" : "BBBB").join("-");
        return sequenceSize === -1 && bytes.length === 73
            && bytes.every((value, i) => value === sample.charCodeAt(i));
    });
    postMessage({found: results.length, exact, ms, heap: module.HEAPU8.byteLength});
};
