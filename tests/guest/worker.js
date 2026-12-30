// Test-only worker. Receive a synthetic File and return timings and status only.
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

onmessage = async ({data: file}) => {
    if (file.size > 17 * 1024 * 1024) {
        postMessage({status: "oversized"});
        return;
    }
    const start = performance.now();
    const buffer = await file.arrayBuffer();
    const fs = Module.FS;
    fs.writeFile("probe.moose", new Uint8Array(buffer), {canOwn: true});
    // Verify that MEMFS reuses the input, so it only counts once.
    if (fs.lookupPath("probe.moose").node.contents.buffer !== buffer) {
        throw Error("unexpected input copy");
    }
    const loaded = performance.now();
    const exit = Module.callMain([]);
    fs.unlink("probe.moose");
    postMessage({
        status: exit === 0 ? outcome : "failed",
        load: loaded - start,
        verify: performance.now() - loaded,
        heap: Module.HEAPU8.byteLength,
        input: buffer.byteLength,
    });
};
