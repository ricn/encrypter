"use strict";
// One active scan. Permission prompts may outlive both a scan and its file.
function guestCamera(video, button, selectedFile, accept, retry) {
    const unavailable = "Couldn’t use the camera. Allow camera access or paste or type the key.";
    const invalid = "Couldn’t scan a single guest QR. Try again with just the code in view or enter the key.";
    const timeout = "Camera scan timed out. Try again or enter the key.";
    const cancelled = "Camera stopped. Paste or type the guest key.";
    const supported = window.isSecureContext && navigator.mediaDevices?.getUserMedia &&
        video.requestVideoFrameCallback && video.cancelVideoFrameCallback && window.WebAssembly;
    button.hidden = !supported;
    let active, asking = false, bundle;

    function stopTracks(stream) {
        for (const track of stream.getTracks()) {
            track.onended = null;
            track.stop();
        }
    }

    function stop() {
        const scan = active;
        if (!scan) return;
        active = null;
        clearTimeout(scan.timer);
        if (scan.callback != null) video.cancelVideoFrameCallback(scan.callback);
        if (scan.stream) {
            scan.stream.onaddtrack = scan.stream.onremovetrack = null;
            stopTracks(scan.stream);
        }
        video.onerror = null;
        video.srcObject = null;
        video.hidden = true;
        if (scan.canvas) scan.canvas.width = scan.canvas.height = 0;
        scan.worker?.terminate();
        if (scan.url) URL.revokeObjectURL(scan.url);
        button.textContent = "Scan QR";
        button.disabled = asking;
    }

    function cancel() {
        if (active) retry(cancelled, false);
    }

    function valid(scan) {
        if (scan !== active) return false;
        if (scan.file !== selectedFile() || document.hidden) cancel();
        else if (performance.now() >= scan.deadline) retry(timeout);
        return scan === active;
    }

    function watch(scan, deadline) {
        clearTimeout(scan.timer);
        scan.deadline = deadline;
        scan.timer = setTimeout(() => {
            // Timers can also fire just before the monotonic deadline.
            if (valid(scan)) watch(scan, deadline);
        }, Math.max(0, deadline - performance.now()));
    }

    function fits(width, height) {
        return Number.isInteger(width) && Number.isInteger(height) && width > 0 && height > 0 &&
            width <= 1280 && height <= 1280 && width * height <= 921600;
    }

    function next(scan) {
        if (!valid(scan) || !scan.ready || !scan.playing || scan.inFlight || scan.callback != null) return;
        try {
            scan.callback = video.requestVideoFrameCallback((_, frame) => capture(scan, frame));
        } catch {
            retry(unavailable);
        }
    }

    function capture(scan, frame) {
        if (!valid(scan)) return;
        scan.callback = null;
        const now = performance.now();
        if (now < scan.nextStart) return next(scan);
        watch(scan, Math.min(scan.end, now + 200));
        scan.nextStart = now + 200;
        scan.inFlight = ++scan.count;
        try {
            const {videoWidth:w, videoHeight:h} = video;
            const settings = scan.track.getSettings();
            if (scan.track.readyState !== "live" || !fits(settings.width, settings.height) ||
                !fits(frame.width, frame.height) || !fits(w, h)) return retry(unavailable);
            // No resizing. Only the canvas and one transferred RGBA8 plane
            // live outside Wasm. Together they occupy at most 7,372,800 bytes.
            const canvas = scan.canvas ??= document.createElement("canvas");
            if (canvas.width !== w || canvas.height !== h) {
                canvas.width = canvas.height = 0;
                canvas.width = w;
                canvas.height = h;
            }
            const context = canvas.getContext("2d", {willReadFrequently:true});
            context.drawImage(video, 0, 0);
            const pixels = context.getImageData(0, 0, w, h).data;
            if (!(pixels instanceof Uint8ClampedArray) || pixels.byteOffset ||
                pixels.byteLength !== w * h * 4 || pixels.buffer.byteLength !== pixels.byteLength)
                return retry(unavailable);
            if (valid(scan)) scan.worker.postMessage({
                pixels, width:w, height:h, frame:scan.inFlight,
                deadline:performance.timeOrigin + scan.deadline,
            }, [pixels.buffer]);
        } catch {
            if (valid(scan)) retry(unavailable);
        }
    }

    function receive(scan, data) {
        if (!valid(scan)) return;
        if (data?.ready && !scan.ready) {
            scan.ready = true;
            return next(scan);
        }
        if (data?.error || !scan.inFlight || data?.frame !== scan.inFlight) return retry(invalid);
        scan.inFlight = 0;
        if (data.key instanceof Uint8Array && data.key.byteLength === 73 &&
            data.key.byteOffset === 0 && data.key.buffer.byteLength === 73) {
            stop();
            accept(data.key);
        } else if (Object.keys(data).length === 1 && scan.count < 150) {
            watch(scan, scan.end);
            next(scan);
        } else retry(invalid);
    }

    async function start() {
        const file = selectedFile();
        if (!supported || active || asking || !file || document.hidden) return;
        const scan = active = {file, end:performance.now() + 30000, count:0, nextStart:0};
        watch(scan, scan.end);
        button.textContent = "Cancel scan";
        const fail = () => { if (valid(scan)) retry(unavailable); };
        try {
            bundle ??= new Blob([Uint8Array.from(atob("@DECODER@"), c => c.charCodeAt(0))],
                                {type:"text/javascript"});
            scan.url = URL.createObjectURL(bundle);
            scan.worker = new Worker(scan.url);
            scan.worker.onerror = event => { event.preventDefault(); fail(); };
            scan.worker.onmessageerror = fail;
            scan.worker.onmessage = ({data}) => receive(scan, data);
            asking = true;
            let stream;
            try {
                stream = await navigator.mediaDevices.getUserMedia({
                    video:{width:{ideal:640, max:1280}, height:{ideal:480, max:720}}, audio:false,
                });
            } finally {
                asking = false;
                button.disabled = false;
            }
            if (!valid(scan)) return stopTracks(stream);
            scan.stream = stream;
            const tracks = stream.getTracks();
            if (tracks.length !== 1 || tracks[0].kind !== "video" || tracks[0].readyState !== "live")
                return fail();
            scan.track = tracks[0];
            scan.track.onended = video.onerror = fail;
            stream.onaddtrack = stream.onremovetrack = fail;
            video.srcObject = stream;
            video.hidden = false;
            await video.play();
            if (!valid(scan)) return;
            scan.playing = true;
            video.parentElement.scrollIntoView({block:"nearest"});
            next(scan);
        } catch {
            fail();
        }
    }

    document.addEventListener("visibilitychange", () => { if (document.hidden) cancel(); });
    document.addEventListener("freeze", cancel);
    document.addEventListener("keydown", event => { if (event.key === "Escape") cancel(); });
    return {start, stop, cancel, get active() { return !!active; }};
}
