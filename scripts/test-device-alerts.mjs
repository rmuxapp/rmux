// Run the real dashboard in an isolated blank document. The permission
// prompt, service worker, push manager and HTTPS requests are all doubles.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

export async function testDeviceAlerts({ send, evaluate, until, capture }) {
    const read = name => readFileSync(new URL("../crates/rmux-desktop/src/remote/" + name, import.meta.url), "utf8");
    const html = read("index.html").replace(/<link .*?>|<script .*?<\/script>/g, "")
        .replace("</head>", "<style>" + read("app.css") + "</style></head>");
    const { frameTree } = await send("Page.getFrameTree");
    await send("Emulation.setDeviceMetricsOverride", { width: 320, height: 740, deviceScaleFactor: 2, mobile: true });
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await send("Page.setDocumentContent", { frameId: frameTree.frame.id, html });
    const source = read("app.js");
    await evaluate(`
        const mock = { calls: [], registers: 0, removed: 0, consent: false };
        const manager = {
            getSubscription: async () => mock.subscription,
            subscribe: async options => {
                if (mock.hold) await new Promise(resolve => mock.finish = resolve);
                return mock.subscription = {
                    endpoint: "https://example.invalid/push",
                    options,
                    unsubscribe: async () => { mock.removed++; mock.subscription = null; return true; }
                };
            }
        };
        const registration = { pushManager: manager };
        const worker = {
            register: async () => mock.registers++,
            ready: Promise.resolve(registration),
            getRegistration: async () => registration
        };
        const prompt = { requestPermission: () => new Promise(resolve => mock.answer = resolve) };
        const api = async (path, options) => {
            if (path === "/claim") {
                mock.claims++;
                if (mock.drop) throw Error();
                if (mock.reject) return {status: 403, ok: false};
                return {ok: true, json: async () => ({
                    key: "device-key", code: "ABCD1234", host: "aabbccddee", hostMs: 120000
                })};
            }
            if (path === "/status") {
                mock.auth = options.headers.Authorization;
                return {status: 200, json: async () => ({
                    host: "aabbccddee", accessMs: 119000, reports: []
                })};
            }
            mock.calls.push([path, options.headers["X-Rmux-Ticket"]]);
            return { ok: !mock.fail };
        };
        const phone = { Notification: prompt, PushManager: manager, confirm: () => mock.consent,
            addEventListener: window.addEventListener.bind(window) };
        (function(window, navigator, location, Notification, fetch) {
            ${source}
            session = { key: "fixture", host: "e81f35bf24" };
            el("identity").hidden = el("deviceLabel").hidden = el("leave").hidden = false;
            el("invite").hidden = true;
            el("host").textContent = session.host;
            el("device").textContent = "753F2AB1";
            render([]);
            mock.grant = (key, active = false) => showAlerts(key ? {public: key, active} : null);
            mock.pause = pause;
            mock.offline = showRecovery;
            mock.reset = reset;
        })(phone, {serviceWorker: worker}, {protocol:"https:", origin:"https://demo.test.ts.net:4593", hash:""}, prompt, api);
        const button = document.getElementById("toggle");
        const panel = document.getElementById("alerts");
        mock.grant("AQI");
    `);
    await capture("mobile-alerts-opt-in");
    await evaluate("button.click(); mock.grant('AQI')");
    assert(await evaluate("button.disabled && button.textContent.includes('Enabling')"));
    await evaluate("mock.grant('AwQ'); mock.answer('granted')");
    assert(await evaluate("!button.disabled && mock.registers === 0 && !mock.calls.length"));
    await evaluate("button.click(); mock.answer('denied')");
    await until("!button.disabled && document.getElementById('notice').textContent.includes('permissions')");
    await evaluate("mock.hold = true; button.click(); mock.answer('granted')");
    await until("!!mock.finish");
    await evaluate("mock.grant(null); mock.finish()");
    await until("mock.removed === 1");
    assert(await evaluate("panel.hidden && !mock.calls.length"));
    await evaluate("mock.hold = false; mock.grant('BQY'); button.click(); mock.answer('granted')");
    await until("button.textContent === 'Turn off alerts'");
    assert.deepEqual(await evaluate("mock.calls"), [["/alerts", "BQY"]]);
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
    await capture("mobile-alerts-active");
    await evaluate("button.click()");
    await until("mock.removed === 2 && !button.disabled");
    assert.deepEqual(await evaluate("mock.calls[1]"), ["/mute", "BQY"]);
    // A subscription owned by another tab must survive a declined replacement.
    await evaluate(`mock.subscription = {options: {applicationServerKey: Uint8Array.of(42)},
        unsubscribe: async () => {mock.removed++; return true}};
        button.click(); mock.answer("granted")`);
    await until("!button.disabled");
    assert(await evaluate("mock.removed === 2 && mock.calls.length === 2"));
    await evaluate("mock.subscription = null; mock.fail = true; button.click(); mock.answer('granted')");
    await until("mock.removed === 3 && !button.disabled");
    assert(await evaluate("document.getElementById('notice').textContent.includes('Could not')"));
    await evaluate("button.click(); mock.pause(); mock.answer('granted')");
    assert(await evaluate("panel.hidden && !button.onclick && mock.calls.length === 3"));
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await evaluate("mock.offline()");
    assert(await evaluate(`!document.getElementById("recovery").hidden &&
        document.getElementById("routeLabel").textContent === "Tailscale" &&
        document.getElementById("restartHint").textContent.includes("Scan") &&
        !document.body.innerText.includes("SSH") && !document.body.innerText.includes("port ")`));
    await capture("mobile-tailnet-offline");
    await evaluate(`
        mock.reset("Connect"); mock.claims = 0; mock.drop = true;
        const link = document.getElementById("link"), form = document.getElementById("invite");
        const connect = (port, letter) => {
            link.value = "https://demo.test.ts.net:" + port + "/#" + letter.repeat(64);
            form.requestSubmit();
        };
        link.value = "private invitation"; mock.pause();
    `);
    assert(await evaluate("!link.value"));
    await evaluate("connect(9999, 'a')");
    assert(await evaluate("!mock.claims && !link.value"));
    await evaluate("connect(4593, 'b')");
    await until("!form.hidden && document.getElementById('status').textContent.includes('interrupted')");
    assert(await evaluate("!link.value && mock.claims === 1 && document.getElementById('identity').hidden"));
    await capture("mobile-invite-interrupted");
    await evaluate("mock.drop = false; mock.reject = true; connect(4593, 'c')");
    await until("!form.hidden && document.getElementById('status').textContent.includes('declined')");
    assert(await evaluate("mock.claims === 2 && !link.value"));
    await evaluate("mock.reject = false; connect(4593, 'd')");
    await until("document.getElementById('device').textContent === 'ABCD1234'");
    assert(await evaluate("mock.claims === 3 && mock.auth === 'Bearer device-key' && form.hidden && !link.value"));
    await evaluate("mock.reset('End of test')");
}
