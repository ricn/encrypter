"use strict";
(() => {
    const $ = id => document.getElementById(id);
    const key = $("key");
    const limit = 33 * 1024 * 1024;
    const ready = "Ready to open files offline";
    const unsupported = "This browser can’t download the decrypted file locally. Try a supported browser.";
    const badKey = "Check the guest key and try again with the matching attachment.";
    const badPaste = "Paste only the single line starting with MG1- (not the full message).";
    const failed = "We couldn’t verify the attachment. Ask the sender for a fresh pair.";
    let bundle, workerUrl, active, selected, checked, downloadUrl, timer, epoch = 0;
    let available = false;
    let pendingKey;
    const scan = $("scan");
    const camera = guestCamera($("preview"), scan, () => selected, verify, retry);

    function display(step, message, error = false) {
        if ($("status").textContent !== message) $("status").textContent = message;
        $("status").dataset.error = error;
        key.setAttribute("aria-invalid", String(message === badKey || message === badPaste));
        key.setAttribute("aria-describedby", step === "entry" && error
            ? "status selection key-help" : "selection key-help");
        $("select").hidden = !["select", "entry"].includes(step);
        for (const id of ["entry", "progress", "review"]) $(id).hidden = id !== step;
        $("choose").disabled = $("file").disabled = !available;
        $("check").disabled = step !== "entry" || !key.value;
        $("download").disabled = step !== "review";
    }

    function stop() {
        ++epoch;
        camera.stop();
        clearTimeout(timer);
        if (active) active.terminate();
        if (pendingKey?.byteLength) pendingKey.fill(0);
        pendingKey = null;
        if (workerUrl) URL.revokeObjectURL(workerUrl);
        workerUrl = active = checked = null;
        key.value = $("file").value = "";
        for (const id of ["name", "size", "signer"]) $(id).textContent = "";
        $("download").disabled = true;
    }

    function reset(message = ready, error = false) {
        stop();
        selected = null;
        $("selection").textContent = "or drop a guest attachment here";
        $("choose").textContent = "Choose file";
        display("select", message, error);
        if (error && available) $("choose").focus();
    }

    function retry(message, error = true) {
        stop();
        display("entry", message, error);
        const status = $("status");
        const showError = error && key.getBoundingClientRect().bottom - status.getBoundingClientRect().top + 8 <= innerHeight;
        key.focus({preventScroll:true});
        if (showError) status.scrollIntoView({block:"start"});
        else {
            $("entry").scrollIntoView({block:"center"});
            key.scrollIntoView({block:"nearest"});
        }
    }

    function worker() {
        // WebKit can load the URL asynchronously after new Worker returns.
        workerUrl = URL.createObjectURL(bundle);
        active = new Worker(workerUrl);
        const current = active;
        const fail = () => {
            if (current !== active) return;
            if (available) retry("The local reader stopped. Try again.");
            else reset(unsupported, true);
        };
        current.onerror = event => { event.preventDefault(); fail(); };
        current.onmessageerror = fail;
        timer = setTimeout(fail, 120000);
        return current;
    }

    function start() {
        available = false;
        reset("Checking your browser…");
        try {
            const root = document.documentElement;
            const complete = root.dataset.reader === "@REVISION@" &&
                getComputedStyle(root).getPropertyValue("--reader-revision").trim() === "@REVISION@";
            if (!complete || location.href !== location.origin + "/" || window.top !== window) {
                return reset("Reader not ready. Open the complete reader at its fixed address without extra parameters.", true);
            }
            const link = document.createElement("a");
            if (!window.isSecureContext || !window.WebAssembly || !File.prototype.arrayBuffer ||
                !("download" in link) || typeof link.click !== "function" || !window.TextEncoder ||
                typeof URL.revokeObjectURL !== "function" || typeof Worker.prototype.terminate !== "function") {
                throw Error();
            }
            bundle ??= new Blob([Uint8Array.from(atob("@WORKER@"), c => c.charCodeAt(0))],
                                {type:"text/javascript"});
            const probe = worker();
            probe.onmessage = ({data}) => {
                if (active !== probe) return;
                available = data.status === "ready";
                reset(available ? ready : unsupported, !available);
            };
        } catch {
            reset(unsupported, true);
        }
    }

    async function select(files) {
        if (!available) return;
        const [file] = files;
        const count = files.length;
        reset("Checking the attachment…");
        const current = epoch;
        if (count !== 1) return reset("Choose one guest attachment.", true);
        if (file.size > limit) return reset("Choose a guest attachment of at most 33 MiB.", true);
        try {
            const prefix = new Uint8Array(await file.slice(0, 10).arrayBuffer());
            if (epoch !== current) return;
            const family = String.fromCharCode(...prefix.slice(0, 7));
            if (family === "MOOSECT") return reset("This is a regular archive. Ask the sender for a guest copy.", true);
            if (family !== "MOOSEGT" || prefix[7] !== 1 || prefix[8] !== 1 ||
                ![0, 2, 4].includes(prefix[9]) || file.size < 86) {
                return reset("Choose a supported Mooseoft guest attachment.", true);
            }
            selected = file;
            $("selection").textContent = file.name;
            $("choose").textContent = "Change file";
            retry("Enter the key you received separately.", false);
        } catch {
            if (epoch === current) reset("Couldn’t read this file. Save it to this device and try again.", true);
        }
    }

    function verify(scanned) {
        if (!scanned && !key.value) return camera.cancel();
        camera.stop();
        if (!available || !selected || active) return;
        if (!scanned && ![60, 73].includes(key.value.length)) return retry(badKey);
        const credential = pendingKey = scanned ?? new TextEncoder().encode(key.value);
        key.value = "";
        display("progress", "Checking the complete file and signature…");
        $("cancel").focus();
        try {
            const current = worker();
            current.onmessage = async ({data}) => {
                if (active !== current) return;
                if (data.status === "ready") {
                    try {
                        const file = await selected.slice(0, limit + 1).arrayBuffer();
                        if (current !== active) return;
                        if (file.byteLength !== selected.size) return reset("File changed. Choose it again.", true);
                        current.postMessage({file, key:credential, qr:!!scanned}, [file, credential.buffer]);
                    } catch {
                        if (current === active) reset("Couldn’t read this attachment. Choose it again.", true);
                    } finally {
                        if (credential.byteLength) credential.fill(0);
                    }
                } else if (data.status === "review") {
                    clearTimeout(timer);
                    checked = data.details;
                    $("name").textContent = checked.name;
                    $("size").textContent = checked.length.toLocaleString() + " bytes";
                    $("signer").textContent = checked.signer;
                    display("review", "Review before downloading");
                    $("back").focus();
                } else if (data.status !== "verifying") {
                    retry(["text", "unwrap"].includes(data.status) ? badKey : failed);
                }
            };
        } catch {
            credential.fill(0);
            retry(unsupported);
        }
    }

    function revoke() {
        if (downloadUrl) URL.revokeObjectURL(downloadUrl);
        downloadUrl = null;
    }

    $("download").onclick = () => {
        if (!checked || !active || $("review").hidden) return;
        const current = active;
        display("progress", "Preparing the download…");
        $("cancel").focus();
        timer = setTimeout(() => {
            if (current === active) retry("Download timed out. Check the file again.");
        }, 30000);
        current.onmessage = ({data}) => {
            if (current !== active) return;
            if (data.status !== "approved" || data.content.byteLength !== checked.length) return retry(failed);
            try {
                revoke();
                const link = document.createElement("a");
                link.download = checked.name;
                const blob = new Blob([data.content], {type:"application/octet-stream"});
                new Uint8Array(data.content).fill(0);
                const url = downloadUrl = link.href = URL.createObjectURL(blob);
                link.click();
                setTimeout(() => { if (url === downloadUrl) revoke(); }, 60000);
                reset("Download requested. Check your browser’s downloads.");
                $("status").focus();
                $("status").scrollIntoView({block:"center"});
            } catch {
                revoke();
                retry("Download unavailable. Check your browser’s settings and try again.");
            }
        };
        current.postMessage({approve:true});
    };

    $("choose").onclick = () => {
        camera.cancel();
        $("file").click();
    };
    $("file").onchange = event => select(event.target.files);
    document.ondragover = event => event.preventDefault();
    document.ondrop = event => {
        event.preventDefault();
        if (event.dataTransfer.files.length) select(event.dataTransfer.files);
    };
    key.onpaste = event => {
        const text = event.clipboardData?.getData("text/plain");
        if (!text || text.length > 73 || /[\r\n]/.test(text)) {
            event.preventDefault();
            retry(text && /[\r\n]/.test(text) ? badPaste : badKey);
        }
    };
    key.oninput = () => {
        if (!selected) return;
        camera.stop();
        if (active || key.value.length > 73) return retry(badKey);
        display("entry", "Enter the key you received separately.");
    };
    key.onkeydown = event => {
        if (event.key !== "Enter" || event.isComposing) return;
        // Moving focus to Cancel during keydown must not activate it too.
        event.preventDefault();
        verify();
    };
    scan.onclick = () => {
        if (camera.active) return camera.cancel();
        if (!available || !selected || active) return;
        key.value = "";
        display("entry", "Allow camera access and hold one guest QR steady. Scanning stops after 30 seconds.");
        camera.start();
    };
    $("check").onclick = () => verify();
    $("clear").onclick = () => { reset(); $("choose").focus(); };
    $("cancel").onclick = $("back").onclick = () => retry("Review canceled. Enter the key to check again.", false);
    window.onpagehide = () => { available = false; reset("Reader closed"); revoke(); };
    window.onpageshow = event => { if (event.persisted) start(); };
    window.onpopstate = () => {
        if (location.href !== location.origin + "/") start();
        else if (available) reset();
    };
    start();
})();
