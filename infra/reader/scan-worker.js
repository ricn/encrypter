// No attachment or permission access. One instance for one camera session.
(() => {
    let decoder, ended = false, previous = 0;
    function finish(key) {
        ended = true;
        if (key) postMessage({key, frame:previous}, [key.buffer]);
        else postMessage({error:true});
    }
    const expired = deadline => performance.timeOrigin + performance.now() >= deadline;

    onmessage = ({data}) => {
        if (ended) return;
        try {
            const {pixels, width, height, frame, deadline} = data;
            if (!decoder || frame !== previous + 1 || frame > 150 ||
                !Number.isFinite(deadline) || expired(deadline) ||
                !Number.isInteger(width) || !Number.isInteger(height) ||
                width < 1 || height < 1 || width > 1280 || height > 1280 || width * height > 921600 ||
                !(pixels instanceof Uint8ClampedArray) || pixels.byteOffset ||
                pixels.byteLength !== width * height * 4 || pixels.buffer.byteLength !== pixels.byteLength)
                return finish();
            previous = frame;
            const heap = decoder.HEAPU8;
            const start = decoder._frame_buffer();
            heap.set(pixels, start);
            pixels.fill(0);
            if (expired(deadline)) return finish();
            const result = decoder._decode_frame(width, height, pixels.byteLength);
            heap.fill(0, start, start + pixels.byteLength);
            if (expired(deadline) || result < 0 || result > heap.byteLength - 73) return finish();
            if (result === 0) return postMessage({frame});
            const key = heap.slice(result, result + 73);
            heap.fill(0, result, result + 73);
            finish(key);
        } catch {
            finish();
        }
    };
    createDecoder({
        async instantiateWasm(imports, receive) {
            try {
                const wasm = Uint8Array.from(atob(decoderWasm), c => c.charCodeAt(0));
                const result = await WebAssembly.instantiate(wasm, imports);
                receive(result.instance, result.module);
            } catch {
                finish();
            }
        },
        print() {}, printErr() {},
    }).then(module => {
        if (module.HEAPU8.byteLength !== 24 * 1024 * 1024) return finish();
        decoder = module;
        postMessage({ready:true});
    }).catch(() => finish());
})();
