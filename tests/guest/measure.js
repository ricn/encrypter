const measure = (file, cancel, options = {}) => new Promise((resolve, reject) => {
    const {marker = false, beforeInput, signal} = options;
    const start = performance.now();
    const worker = new Worker("worker.js");
    const metrics = {};
    let timer;
    const stop = () => {
        clearTimeout(timer);
        signal?.removeEventListener("abort", abort);
        worker.terminate();
    };
    const fail = error => {
        stop();
        reject(error);
    };
    const abort = () => fail(new DOMException("Canceled", "AbortError"));
    if (signal?.aborted) return abort();
    signal?.addEventListener("abort", abort);
    const timeout = () => fail(Error("worker timed out"));
    timer = setTimeout(timeout, 15000);
    worker.onerror = event => fail(Error(event.message));
    worker.onmessage = async ({data}) => {
        if (data.status === "ready") {
            metrics.startup = performance.now() - start;
            try {
                if (beforeInput) {
                    // Bound the manual disconnect step separately from worker execution.
                    clearTimeout(timer);
                    timer = setTimeout(() => fail(new DOMException("Trial expired", "TimeoutError")), 120000);
                    await beforeInput();
                    if (signal?.aborted) return;
                    clearTimeout(timer);
                    timer = setTimeout(timeout, 15000);
                }
                worker.postMessage({file, marker});
            } catch (error) {
                fail(error);
            }
            return;
        }
        if (data.status === "opened" && !cancel) return;
        const before = performance.now();
        stop();
        if (cancel && data.status === "opened") {
            metrics.terminate = performance.now() - before;
            worker.onmessage = () => reject(Error("late worker result"));
            setTimeout(() => resolve({...metrics, status: "cancelled"}), 500);
        } else {
            resolve({...metrics, ...data});
        }
    };
});
