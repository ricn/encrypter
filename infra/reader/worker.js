// Each worker owns a single verification and at most one approval.
let outcome;
let started = false;
var Module = {
    noInitialRun: true,
    printErr() {},
    noExitRuntime: true,
    onRuntimeInitialized() {
        postMessage({status: "ready"});
    },
    print(value) {
        if (value === "verifying") postMessage({status: value});
        else if (["review", "unwrap", "role", "integrity", "size", "text", "unsupported"].includes(value)) outcome = value;
        else outcome = "failed";
    },
};

// The standalone test harness loads an external module. Local builds embed it.
if (typeof embeddedWasm !== "undefined") {
    Module.instantiateWasm = async (imports, receive) => {
        try {
            const wasm = Uint8Array.from(atob(embeddedWasm), c => c.charCodeAt(0));
            const result = await WebAssembly.instantiate(wasm, imports);
            receive(result.instance, result.module);
        } catch {
            postMessage({status: "failed"});
        }
    };
}

onmessage = ({data}) => {
    const fs = Module.FS;
    if (data.approve === true) {
        if (Module._mooseoft_approve_sample() !== 1) {
            postMessage({status: "refused"});
            return;
        }
        const content = fs.readFile("approved").buffer;
        fs.unlink("approved");
        postMessage({status: "approved", content}, [content]);
        return;
    }
    if (started) throw Error("worker already used");
    started = true;
    if (data.file.byteLength > 34603008 || data.key.byteLength > 73) {
        data.key.fill(0);
        postMessage({status: "size"});
        return;
    }
    try {
        fs.writeFile("attachment", new Uint8Array(data.file), {canOwn:true});
        fs.writeFile("credential", data.key, {canOwn:true});
        if (data.qr) fs.writeFile("qr", "");
        const exit = Module.callMain([]);
        const result = {status: exit === 0 ? outcome : "failed", heap: Module.HEAPU8.byteLength};
        if (result.status === "review") {
            const [name, length, signer] = fs.readFile("review", {encoding:"utf8"}).split("\n");
            fs.unlink("review");
            result.details = {name, length:Number(length), signer};
        }
        postMessage(result);
    } finally {
        data.key.fill(0);
        fs.unlink("credential");
        fs.unlink("attachment");
        if (data.qr) fs.unlink("qr");
    }
};
