// Safari WebDriver. Return only counters, durations and fixed test labels.
const [action, name, key, size, done] = arguments;
const $ = id => document.getElementById(id);
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
let step = "select";
function check(condition) {
    if (!condition) throw Error();
}
async function verify() {
    while ($("selection").textContent !== name || $("entry").hidden) await wait(10);
    $("key").value = key;
    $("key").dispatchEvent(new Event("input"));
    check(!$("check").disabled);
    let canceled = false;
    const Original = window.Worker;
    if (action === "cancel") {
        window.Worker = class extends Original {
            constructor(...args) {
                super(...args);
                this.addEventListener("message", ({data}) => {
                    if (data.status === "verifying") {
                        canceled = true;
                        $("cancel").click();
                    }
                });
            }
        };
    }
    step = "verify";
    const start = performance.now();
    $("check").click();
    window.Worker = Original;
    while (!$("progress").hidden) await wait(5);
    const ms = performance.now() - start;
    if (action === "review" || action === "leave") {
        step = "review";
        check(!$("review").hidden && !$("download").disabled);
        check(document.activeElement === $("back") && $("name").textContent === "sample.bin");
        check($("size").textContent === size.toLocaleString() + " bytes");
        if (action === "leave") {
            window.oldDownload = $("download");
            addEventListener("pageshow", event => { window.restored = event.persisted; }, {once:true});
            return ms;
        }
        $("back").click();
    } else if (action === "cancel") {
        step = "cancel";
        check(canceled && $("status").textContent.startsWith("Review canceled"));
    } else {
        step = "wrong key";
        check($("key").getAttribute("aria-invalid") === "true");
    }
    return ms;
}
async function run() {
    let ms;
    if (action === "back") {
        step = "history restoration";
        check(window.restored && window.oldDownload);
        while ($("choose").disabled) await wait(10);
        window.oldDownload.click();
    } else {
        ms = await verify();
        if (action === "leave") return done({ok:true});
    }
    step = "reset";
    await wait(500);
    check($("entry").hidden === (action === "back"));
    check($("review").hidden && $("download").disabled);
    check(!$("key").value && !$("file").value);
    check(["name", "size", "signer"].every(id => !$(id).textContent));
    step = "audit";
    const state = await auditReader();
    check(!Object.values(state.storage).some(Boolean));
    check(!state.downloads && !state.workers && !state.urls && !state.attempts && !state.violations);
    check(state.heap > 0 && state.heap <= 128 * 1024 * 1024);
    if (action !== "back") $("clear").click();
    done({ok:true, ms, heap:state.heap});
}
run().catch(() => done({ok:false, step}));
