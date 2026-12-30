// Test-only worker. No bytes from the verified file leave the worker.
var Module = {
    noInitialRun: true,
    onRuntimeInitialized() {
        postMessage({status: "ready"});
    },
    print(status) {
        if (status === "opened") postMessage({status});
        else outcome = status;
    },
};
let outcome;

onmessage = async ({data: {file, marker}}) => {
    if (file.size > 17 * 1024 * 1024) {
        postMessage({status: "oversized"});
        return;
    }
    const start = performance.now();
    let buffer;
    try {
        buffer = await file.arrayBuffer();
    } catch {
        postMessage({status: "unreadable"});
        return;
    }
    const fs = Module.FS;
    fs.writeFile("probe.moose", new Uint8Array(buffer), {canOwn: true});
    // Verify that MEMFS reuses the input, so it only counts once.
    if (fs.lookupPath("probe.moose").node.contents.buffer !== buffer) {
        throw Error("unexpected input copy");
    }
    const loaded = performance.now();
    const exit = Module.callMain([]);
    fs.unlink("probe.moose");
    const result = {
        status: exit === 0 ? outcome : "failed",
        load: loaded - start,
        verify: performance.now() - loaded,
        heap: Module.HEAPU8.byteLength,
        input: buffer.byteLength,
    };
    if (marker && result.status === "verified") {
        // Model a transferable export buffer without reading the Rust stage.
        const sample = new Uint8Array(4 * 1024 * 1024);
        for (let i = 0; i < sample.length; i++) sample[i] = i % 256;
        result.sample = sample.buffer;
        postMessage(result, [sample.buffer]);
    } else {
        postMessage(result);
    }
};
