// Test context only. Track counts and sizes, never contents or URL strings in reports.
(() => {
    const urls = new Map(), workers = new Set();
    let attempts = 0, downloads = 0, violations = 0, heap = 0, startup;
    for (const method of ["debug", "info", "log", "warn", "error", "trace"]) {
        console[method] = () => violations++;
    }
    const create = URL.createObjectURL, revoke = URL.revokeObjectURL;
    URL.createObjectURL = blob => {
        const url = create.call(URL, blob);
        urls.set(url, blob.type);
        return url;
    };
    URL.revokeObjectURL = url => {
        if (!urls.delete(url)) violations++;
        return revoke.call(URL, url);
    };
    const click = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function () {
        downloads++;
        if (urls.get(this.href) !== "application/octet-stream") violations++;
        return click.call(this);
    };
    window.Worker = class extends Worker {
        constructor(url, options) {
            super(url, options);
            if (urls.get(url) !== "text/javascript") violations++;
            workers.add(this);
            this.addEventListener("message", ({data}) => {
                if (data.heap) heap = Math.max(heap, data.heap);
            });
        }
        terminate() {
            if (!workers.delete(this)) violations++;
            super.terminate();
        }
    };
    // Deny the APIs without granting permissions or touching the system clipboard.
    const deny = async () => {
        attempts++;
        throw new DOMException("Access denied", "NotAllowedError");
    };
    Object.defineProperties(navigator, {
        clipboard: {value: {read:deny, readText:deny, write:deny, writeText:deny}},
        mediaDevices: {value: {getUserMedia:deny}},
    });
    addEventListener("securitypolicyviolation", () => violations++);
    const observer = new MutationObserver(() => {
        if (document.getElementById("choose")?.disabled === false) {
            startup = performance.now();
            observer.disconnect();
        }
    });
    observer.observe(document, {subtree:true, attributes:true, attributeFilter:["disabled"]});

    window.liveReaderUrls = () => urls.size;
    window.auditReader = async () => {
        const storage = {
            local: localStorage.length, session: sessionStorage.length,
            cookies: !!document.cookie, history: history.state !== null,
            cache: (await caches.keys()).length,
            registrations: (await navigator.serviceWorker.getRegistrations()).length,
        };
        if (indexedDB.databases) storage.databases = (await indexedDB.databases()).length;
        if (navigator.storage?.getDirectory) {
            const directory = await navigator.storage.getDirectory();
            storage.files = !(await directory.keys().next()).done;
        }
        return {storage, attempts, downloads, violations, heap, startup,
                workers:workers.size, urls:urls.size};
    };
})();
