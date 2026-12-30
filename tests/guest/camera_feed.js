// Test-only camera. No OS permissions, system clipboard or physical devices.
window.feed = {
    calls:0, frames:0, workers:0, violations:0, tracks:[], mode:"deny", manual:false,
    stopped() { return this.tracks.every(t => t.readyState === "ended"); },
    show(symbols, width = 640, height = 480) {
        const canvas = this.canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = "white";
        ctx.fillRect(0, 0, width, height);
        ctx.fillStyle = "black";
        for (const [i, symbol] of symbols.entries()) {
            const x = width/2/symbols.length * (2*i+1) - 3 * symbol.length;
            symbol.forEach((row, y) => row.forEach((bit, j) => {
                if (bit) ctx.fillRect(x+6*j, 100+6*y, 6, 6);
            }));
        }
    },
};
addEventListener("securitypolicyviolation", () => feed.violations++);
Object.defineProperty(navigator, "mediaDevices", {value: {
    async getUserMedia({video, audio}) {
        feed.calls++;
        if (audio !== false || video.width.max !== 1280 || video.height.max !== 720) feed.violations++;
        if (feed.mode === "deny") throw new DOMException("", "NotAllowedError");
        if (feed.mode === "pending") await new Promise(resolve => { feed.grant = resolve; });
        const source = feed.canvas;
        const stream = source.captureStream(10);
        if (feed.mode === "multiple") stream.addTrack(stream.getTracks()[0].clone());
        feed.tracks.push(...stream.getTracks());
        const id = setInterval(() => {
            if (!stream.active) return clearInterval(id);
            source.getContext("2d").fillRect(0, 0, 1, 1);
        }, 80);
        return stream;
    },
}});
const realNow = performance.now.bind(performance);
feed.jump = 0;
performance.now = () => realNow() + feed.jump;
// Exercise the frame deadline before the decoder receives any pixels.
const readPixels = CanvasRenderingContext2D.prototype.getImageData;
CanvasRenderingContext2D.prototype.getImageData = function (...args) {
    const image = readPixels.apply(this, args);
    if (feed.mode === "slow-capture") {
        feed.slowCapture = true;
        feed.jump += 200;
    }
    return image;
};
window.Worker = class extends Worker {
    constructor(url, options) {
        super(url, options);
        if (++feed.workers > 1) feed.violations++;
        this.addEventListener("message", event => {
            if (!event.data.frame) return;
            // Simulate cancellation after the result was queued but before
            // the application's message handler can use the credential.
            if (feed.mode === "stale" && event.data.key) document.getElementById("scan").click();
            if (feed.mode === "late") feed.jump += 200;
            if (feed.mode === "stall") event.stopImmediatePropagation();
        });
    }
    postMessage(data, transfer) {
        if (data.pixels) {
            const now = performance.now();
            if (this.last && now - this.last < 194) feed.violations++;
            this.last = now;
            feed.frames++;
            if (feed.mode === "padding") data.pixels = data.pixels.subarray(4);
            if (feed.mode === "oversize") data.width = 1281;
        }
        if (data.file && (!feed.stopped() || data.qr === feed.manual)) feed.violations++;
        super.postMessage(data, transfer);
    }
    terminate() {
        feed.workers--;
        super.terminate();
    }
};
