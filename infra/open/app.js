"use strict";

const state = document.querySelector("#status");
const message = document.querySelector("output");
const buttons = document.querySelectorAll("button");

function hex(buffer) {
    return Array.from(new Uint8Array(buffer), n => n.toString(16).padStart(2, "0")).join("");
}

async function hash(buffer) {
    return hex(await crypto.subtle.digest("SHA-256", buffer));
}

async function load(name, types, signal) {
    const response = await fetch(name, {
        credentials: "omit", redirect: "error", cache: "no-store", signal
    });
    const type = response.headers.get("content-type")?.split(";")[0];
    if (!response.ok || !types.includes(type)) throw Error();
    const data = await response.arrayBuffer();
    if (!name.includes(await hash(data))) throw Error();
    return data;
}

async function generate(signal) {
    const [code, wasm] = await Promise.all([
        load("@WORKER@", ["text/javascript", "application/javascript"], signal),
        load("@WASM@", ["application/wasm"], signal)
    ]);

    // Tighten the startup policy before creating the Blob worker, which inherits it.
    const policy = document.createElement("meta");
    policy.httpEquiv = "Content-Security-Policy";
    policy.content = "connect-src 'none'";
    document.head.append(policy);

    const url = URL.createObjectURL(new Blob([code], { type: "text/javascript" }));
    let worker;
    try {
        worker = new Worker(url);
        const sample = await new Promise((resolve, reject) => {
            worker.onerror = worker.onmessageerror = reject;
            worker.onmessage = event => resolve(event.data);
            signal.addEventListener("abort", reject, { once: true });
            worker.postMessage(wasm, [wasm]);
        });
        if (!(sample instanceof ArrayBuffer) || sample.byteLength !== 4194304 ||
            await hash(sample) !== "2b07811057df887086f06a67edc6ebf911de8b6741156e7a2eb1416a4b8b1b2e") {
            throw Error();
        }
        return new Blob([sample], { type: "application/octet-stream" });
    } finally {
        worker?.terminate();
        URL.revokeObjectURL(url);
    }
}

function enable(button, blob, name) {
    button.addEventListener("click", () => {
        button.disabled = true;
        const link = document.createElement("a");
        link.download = name;
        try {
            link.href = URL.createObjectURL(blob);
            document.body.append(link);
            link.click();
            message.textContent = "Download requested. Check your browser’s downloads.";
        } catch {
            message.textContent = "Download request failed. Reconnect and reload to try again.";
        } finally {
            setTimeout(() => {
                if (link.href) URL.revokeObjectURL(link.href);
                link.remove();
            }, 1000);
        }
    }, { once: true });
    button.disabled = false;
}

async function start() {
    try {
        if (!isSecureContext || !("download" in document.createElement("a")) ||
            typeof URL.revokeObjectURL !== "function") throw Error();
        const controller = new AbortController();
        const timer = setTimeout(() => controller.abort(), 12000);
        const sample = await generate(controller.signal).finally(() => clearTimeout(timer));
        if (controller.signal.aborted) throw Error();
        const name = "mooseoft-test-" + hex(crypto.getRandomValues(new Uint8Array(6))) + ".bin";
        enable(buttons[0], sample.slice(0, 0, sample.type), name);
        enable(buttons[1], sample, name);
        state.textContent = "Ready for offline use";
        state.dataset.state = "ready";
        message.textContent = "You can disconnect now. Keep this tab open.";
    } catch {
        state.textContent = "Test unavailable";
        state.dataset.state = "error";
        message.textContent = "Check your connection and reload, or try a different browser.";
    }
}

start();
