"use strict";

// Only the pinned, fixed-size sample generator runs here.
onmessage = async ({ data }) => {
    try {
        const { instance } = await WebAssembly.instantiate(data);
        instance.exports.fill();
        const sample = instance.exports.memory.buffer.slice(0);
        postMessage(sample, [sample]);
    } catch {
        postMessage(null);
    }
    close();
};
