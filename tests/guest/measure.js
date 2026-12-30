const measure = (file, cancel, marker = false, beforeInput = null) => new Promise((resolve, reject) => {
    const start = performance.now();
    const worker = new Worker("worker.js");
    const timer = setTimeout(() => {
        worker.terminate();
        reject(Error("worker timed out"));
    }, 15000);
    const metrics = {};
    const fail = error => {
        clearTimeout(timer);
        worker.terminate();
        reject(error);
    };
    worker.onerror = event => fail(Error(event.message));
    worker.onmessage = async ({data}) => {
        if (data.status === "ready") {
            metrics.startup = performance.now() - start;
            try {
                if (beforeInput) await beforeInput();
                worker.postMessage({file, marker});
            } catch (error) {
                fail(error);
            }
            return;
        }
        if (data.status === "opened" && !cancel) return;
        const before = performance.now();
        worker.terminate();
        clearTimeout(timer);
        if (cancel && data.status === "opened") {
            metrics.terminate = performance.now() - before;
            worker.onmessage = () => reject(Error("late worker result"));
            setTimeout(() => resolve({...metrics, status: "cancelled"}), 500);
        } else {
            resolve({...metrics, ...data});
        }
    };
});
