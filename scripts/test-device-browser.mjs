// Driven by agent_remote_two_host_browser. Chrome uses a disposable profile
// and a private debugging pipe. Only fixture listeners receive requests.
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { spawn } from "node:child_process";
import { testDeviceAlerts } from "./test-device-alerts.mjs";
import { writeFileSync, unlinkSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import assert from "node:assert/strict";

const [chrome, dir, ...ports] = process.argv.slice(2);
assert.equal(ports.length, 2);
assert(ports.every(port => /^\d+$/.test(port)));
// Both ends run on one computer. Map only the connection ports, preserving
// the actual URL, Host and Origin that a same-port SSH forward would carry.
let tunnel, lines, forwarded;
async function tunnelReply(command) {
    if (command) tunnel.stdin.write(command + "\n");
    const {value, done} = await lines.next();
    assert(!done, "SSH fixture exited early");
    return value;
}
if (process.env.RMUX_TEST_DEVICE_SSH === "1") {
    tunnel = spawn("python", [fileURLToPath(new URL("./test-device-forward.py", import.meta.url)), ...ports],
        {stdio: ["pipe", "pipe", "inherit"]});
    lines = createInterface({input: tunnel.stdout})[Symbol.asyncIterator]();
    forwarded = (await tunnelReply()).split(" ");
    assert(forwarded.length === 2 && forwarded.every(port => /^\d+$/.test(port)));
}
const routes = forwarded?.map((port, i) => `MAP 127.0.0.1:${ports[i]} 127.0.0.1:${port}`);
const browser = spawn(chrome, [
    ...(routes ? ["--host-resolver-rules=" + routes.join(",")] : []),
    "--headless=new", "--no-first-run", "--disable-background-networking",
    "--disable-sync", "--disable-extensions", "--no-default-browser-check",
    "--user-data-dir=" + join(dir, "profile"), "--remote-debugging-pipe"
], { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] });

const responsePorts = new Map();
let seq = 0, buffer = "", sessionId;
const waiting = new Map();
browser.stdio[4].setEncoding("utf8").on("data", chunk => {
    buffer += chunk;
    let end;
    while ((end = buffer.indexOf("\0")) >= 0) {
        const message = JSON.parse(buffer.slice(0, end));
        buffer = buffer.slice(end + 1);
        if (forwarded && message.method === "Network.responseReceived") {
            const {url, remotePort} = message.params.response;
            const index = ports.findIndex(port => url.startsWith("http://127.0.0.1:" + port + "/"));
            if (index >= 0) {
                assert.equal(remotePort, Number(forwarded[index]), "Request bypassed SSH");
                responsePorts.set(index, (responsePorts.get(index) || 0) + 1);
            }
        }
        if (!message.id) continue;
        const { resolve, reject } = waiting.get(message.id);
        waiting.delete(message.id);
        if (message.error) reject(Error(message.error.message));
        else resolve(message.result);
    }
});
function send(method, params = {}) {
    return new Promise((resolve, reject) => {
        const id = ++seq;
        waiting.set(id, { resolve, reject });
        browser.stdio[3].write(JSON.stringify({ id, method, params, sessionId }) + "\0");
    });
}
async function evaluate(expression) {
    const response = await send("Runtime.evaluate", { expression, returnByValue: true });
    assert(!response.exceptionDetails, expression);
    return response.result.value;
}
async function until(expression) {
    for (let n = 0; n < 125; n++) {
        if (await evaluate(expression)) return;
        await sleep(125);
    }
    throw Error("Timed out waiting for " + expression);
}
async function capture(name) {
    assert(await evaluate("document.documentElement.scrollWidth <= innerWidth"));
    if (process.env.RMUX_TEST_SCREENSHOTS) {
        const { data } = await send("Page.captureScreenshot");
        writeFileSync(join(process.env.RMUX_TEST_SCREENSHOTS, name + ".png"), Buffer.from(data, "base64"));
    }
}
const online = "document.querySelectorAll('article').length === 1 && el('connection').textContent === 'Connected'";
const hiddenText = "el('output').hidden && !el('output').textContent";
const empty = "el('jump').hidden && !el('jump').textContent && !document.querySelector('article') && el('offer').hidden && !el('offerTitle').textContent && !el('offerPrevious').textContent && el('filters').hidden && !el('attentionCount').textContent && !el('total').textContent && el('caughtUp').hidden && " + hiddenText;
async function openScreen() {
    await until("!el('screen').hidden && " + hiddenText);
    await evaluate("el('read').click()");
    await until("el('output').textContent === 'Synthetic terminal text'");
}
const tabs = [], hosts = [];
async function activate(index) {
    sessionId = tabs[index];
    await send("Page.bringToFront");
    await until("!document.hidden");
}
async function network(offline) {
    await send("Network.emulateNetworkConditions", { offline, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
}

const watchdog = setTimeout(() => { browser.kill(); process.exit(1); }, 75000);
try {
    for (const [i, port] of ports.entries()) {
        sessionId = undefined;
        const { targetId } = await send("Target.createTarget", { url: "about:blank" });
        const tab = await send("Target.attachToTarget", { targetId, flatten: true });
        tabs.push(tab.sessionId);
        await activate(i);
        await send("Network.enable");
        await send("Emulation.setDeviceMetricsOverride", { width: i ? 320 : 390, height: 740, deviceScaleFactor: 2, mobile: true });
        await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: i ? "light" : "dark" }] });
        await send("Page.navigate", { url: "http://127.0.0.1:" + port + "/" });
        await until("!!document.getElementById('pair')?.onclick");
        await evaluate("el('pair').click()");
        await until("!el('code').hidden && el('code').textContent.length === 8");
        assert(await evaluate("session.access.mono > performance.now() && el('access').hidden"));
        const code = await evaluate("el('code').textContent");
        assert(await evaluate(`!el('comparison').hidden && el('deviceLabel').hidden &&
            !el('device').textContent && el('codeTime').textContent.endsWith(' left') &&
            timeLeft(session.pending) > 0 && timeLeft(session.pending) <= 120000`));
        await capture(i ? "mobile-code-light" : "mobile-code-dark");
        if (i === 0) {
            await evaluate(`window.codeDeadline = session.pending.mono;
                dispatchEvent(new Event("offline"))`);
            assert(await evaluate(`el('comparison').hidden && !el('code').textContent &&
                !el('device').textContent && !el('codeTime').textContent`));
            await evaluate('dispatchEvent(new Event("online"))');
            await until("!el('comparison').hidden");
            assert.equal(await evaluate("el('code').textContent"), code);
            assert(await evaluate("session.pending.mono <= codeDeadline"));
        } else {
            // The phone may stop showing the code before confirmation arrives.
            await evaluate("session.pending.wall = Date.now() - 1; checkStatus()");
            assert(await evaluate(`el("comparison").hidden && !el("code").textContent &&
                el("connection").textContent === "Checking approval" && !session.approved`));
        }
        writeFileSync(join(dir, "code-" + i), code);
        await until(online);
        assert(await evaluate("!el('access').hidden && el('access').textContent.includes('h ') && !el('access').classList.contains('soon')"));
        assert(await evaluate(`!session.pending && !el("deviceLabel").hidden &&
            el("comparison").hidden && !el("codeTime").textContent && !el("code").textContent`));
        hosts.push(await evaluate("el('host').textContent"));
        assert.match(hosts[i], /^[a-f0-9]{10}$/);
        assert.equal(await evaluate("el('device').textContent"), code);
        assert.equal(await evaluate("document.title"), "rmux · " + hosts[i]);
        assert.equal(await evaluate("document.querySelector('article strong').textContent"), i ? "Claude" : "Codex");
        await capture(i ? "mobile-host-light" : "mobile-host-dark");
    }
    assert.notEqual(hosts[0], hosts[1]);
    await activate(0);
    await until(online);
    const code = await evaluate("el('device').textContent");
    await openScreen();
    await until("!el('reply').hidden && !el('compose').hidden");
    assert(await evaluate("el('read').getBoundingClientRect().bottom <= el('output').getBoundingClientRect().top"));
    assert(await evaluate(`draftTicket && draftTicket !== draftId &&
        el("replyTarget").textContent.includes(session.host) &&
        el("replyTarget").textContent.includes(el("screenTarget").textContent)`));
    await capture("mobile-terminal-reply");
    // A status poll or a frame from another question cannot arm the editor.
    await evaluate(`clearTimeout(timer);
        const frameFetch = window.fetch.bind(window);
        window.fetch = (path, options) => {
            if (path === "/screen") options.headers["X-Rmux-Ticket"] = "stale";
            return frameFetch(path, options);
        };
        el("answer").value = "old question";
        readScreen()`);
    await until(`el("compose").hidden && !el("answer").value &&
        !draftTicket && !el("replyTarget").textContent && !el("output").hidden`);
    await evaluate("window.fetch = frameFetch; readScreen()");
    await until("!!draftTicket && !el('compose').hidden");
    // UTF-8 bytes, not character count. Preserve the entire pasted line
    // for editing instead of silently submitting a truncated answer.
    await evaluate("el('answer').focus()");
    await send("Input.insertText", { text: "Check the tests.\nSend the report." });
    assert(await evaluate(`el("answer").value.includes("\\n") &&
        el("sendDraft").disabled && el("replyError").textContent.includes("line breaks")`));
    await evaluate("el('answer').select()");
    await send("Input.insertText", { text: "界".repeat(171) });
    assert(await evaluate(`el("replyBytes").textContent === "513 / 512 bytes" &&
        el("sendDraft").disabled && !el("replyError").hidden`));
    await evaluate("el('answer').blur(); el('replyError').scrollIntoView({block:'center'})");
    await capture("mobile-reply-limit");
    await evaluate("el('answer').select()");
    await send("Input.insertText", { text: "a".repeat(513) });
    assert(await evaluate("el('answer').value.length === 513 && el('sendDraft').disabled"));
    await evaluate("el('answer').select()");
    await send("Input.insertText", { text: "界".repeat(170) + "ok" });
    assert(await evaluate(`el("replyBytes").textContent === "512 / 512 bytes" &&
        !el("sendDraft").disabled && el("replyError").hidden`));
    // Spend the short reply lifetime in transit without expiring the view.
    await evaluate(`clearTimeout(timer);
        el("answer").blur();
        const earlier = ms => ({mono: performance.now() - ms, wall: Date.now() - ms});
        showScreen({...screenGrant, reply: {...screenGrant.reply, seconds: 1}}, earlier(750));
        readScreen()`);
    await until("el('compose').hidden && !el('answer').value && !el('output').hidden");
    assert(await evaluate("!el('reply').hidden && el('replyState').textContent.includes('closed')"));
    await capture("mobile-reply-expired");
    // Simulate a grant almost spent in transit. A subsequent screen response
    // must not reset the short deadline to the full advertised duration.
    await evaluate(`clearTimeout(timer);
        showScreen({...screenGrant, seconds: 1}, earlier(650));
        readScreen()`);
    await sleep(600);
    assert(await evaluate("el('screen').hidden && " + hiddenText));
    await evaluate("resume()");
    await until(online);
    await openScreen();
    // A short suspension can expire only the reply. The screen and status
    // stay valid. An immediate tap must not submit before the timer runs.
    await until("!el('compose').hidden");
    assert(await evaluate(`clearTimeout(timer);
        const wallNow = Date.now, normalFetch = window.fetch;
        let lateReplies = 0;
        window.fetch = (...args) => {
            if (args[0] === "/draft") { lateReplies++; throw Error(); }
            return normalFetch(...args);
        };
        showScreen({...screenGrant, reply: {...screenGrant.reply, seconds: 1}}, clocks());
        el("answer").value = "expired"; validateDraft();
        Date.now = () => wallNow() + 1500;
        el("sendDraft").click();
        Date.now = wallNow; window.fetch = normalFetch;
        !lateReplies && el("compose").hidden && !el("answer").value &&
        !el("output").hidden && el("connection").textContent === "Connected"`));
    // Hold a new frame until after the terminal deadline, with the
    // connection still fresh. The response cannot restore private text.
    await evaluate(`window.fetch = async (...args) => {
            const response = await normalFetch(...args);
            if (args[0] === "/screen") await new Promise(resolve => window.finishFrame = resolve);
            return response;
        };
        showScreen({...screenGrant, seconds: 1}, clocks());
        readScreen()`);
    await until("!!window.finishFrame");
    await evaluate("Date.now = () => wallNow() + 1500; window.finishFrame()");
    await until("el('screen').hidden && " + hiddenText);
    assert(await evaluate("el('connection').textContent === 'Connected' && !el('answer').value"));
    await evaluate("Date.now = wallNow; window.fetch = normalFetch; resume()");
    await until(online);
    await openScreen();
    // Suspend while a status response is in flight. Advance only the wall
    // clock, as on devices that pause the monotonic browser timer in sleep.
    await until("!el('compose').hidden");
    await evaluate(`clearTimeout(timer);
        const liveFetch = window.fetch.bind(window), realNow = Date.now;
        let staleDrafts = 0;
        window.fetch = async (path, options) => {
            if (path === "/draft") staleDrafts++;
            const result = await liveFetch(path, options);
            if (path === "/status") await new Promise(resolve => window.releaseStale = resolve);
            return result;
        };
        poll(session)`);
    await until("!!window.releaseStale");
    assert(await evaluate(`el("answer").value = "stale private draft"; validateDraft();
        Date.now = () => realNow() + 120000;
        el("sendDraft").click();
        !staleDrafts && !el("answer").value && el("reply").hidden && ` + empty));
    await evaluate("Date.now = realNow; window.fetch = liveFetch; window.releaseStale()");
    await sleep(100);
    assert(await evaluate("el('connection').textContent === 'Reconnecting' && " + empty));
    await capture("mobile-status-stale");
    await evaluate("resume()");
    await until(online);
    await openScreen();
    // Also expire without a tap, even when the wall clock goes backwards.
    await evaluate("clearTimeout(timer); Date.now = () => realNow() - 60000");
    await until("el('connection').textContent === 'Reconnecting' && " + empty);
    await evaluate("Date.now = realNow; resume()");
    await until(online);
    await openScreen();
    // An offline event must scrub text synchronously, even between polls.
    assert(await evaluate(`el("answer").value = "private draft";
        window.dispatchEvent(new Event("offline"));
        !el("answer").value && !draftTicket && !el("replyTarget").textContent && el("reply").hidden && ` + empty));
    await network(true);
    await until("el('connection').textContent === 'Reconnecting' && " + empty);
    // An agent needs attention while the device is disconnected.
    writeFileSync(join(dir, "blocked"), "");
    await network(false);
    await until(online);
    await until("!el('jump').hidden");
    assert(await evaluate(`el("jump").textContent === "1 needs attention" &&
        el("output").hidden && !reading && !draftTicket`));
    await evaluate("scrollTo(0,0)");
    await capture("mobile-reconnected-jump");
    assert(await evaluate(`el("jump").click();
        document.activeElement === el("attention") && session.attentionOnly &&
        el("attention").getBoundingClientRect().bottom <= innerHeight &&
        !reading && el("output").hidden && !draftTicket`));
    unlinkSync(join(dir, "blocked"));
    await until("el('jump').hidden && !el('jump').textContent && !el('caughtUp').hidden");
    await evaluate("el('allAgents').click(); scrollTo(0,0)");
    await openScreen();
    // Delay a pre-send status and the draft response independently. Hide
    // and reopen the same screen while the submitted draft is in flight.
    await evaluate(`clearTimeout(timer);
        const replyFetch = window.fetch.bind(window);
        const replyCalls = [];
        let screenReads = 0;
        window.fetch = async (path, options) => {
            if (path === "/screen") screenReads++;
            if (path === "/draft" || path === "/withdraw-draft")
                replyCalls.push([path, options.body ?? null]);
            const response = await replyFetch(path, options);
            if (path === "/status" && !window.deliverOldStatus)
                await new Promise(resolve => window.deliverOldStatus = resolve);
            if (path === "/draft" && !window.deliverDraft)
                await new Promise(resolve => window.deliverDraft = resolve);
            return response;
        };
        poll(session)`);
    await until("!!window.deliverOldStatus");
    await evaluate("el('answer').focus()");
    await send("Input.insertText", { text: "Review the tests" });
    await evaluate("el('answer').blur(); el('sendDraft').click(); el('sendDraft').click()");
    await until("!!window.deliverDraft");
    assert(await evaluate("el('compose').hidden && !el('answer').value"));
    await evaluate("el('read').click()");
    await openScreen();
    assert(await evaluate("el('compose').hidden && el('withdraw').hidden"));
    await evaluate("window.deliverDraft()");
    await until("el('replyState').textContent.includes('Checking reply')");
    await evaluate("window.deliverOldStatus()");
    await sleep(150);
    assert(await evaluate("el('compose').hidden && el('withdraw').hidden && !el('answer').value"));
    await until("!el('withdraw').hidden && !el('withdraw').disabled");
    await capture("mobile-terminal-pending");
    // Reconnect with a submitted draft. Cancellation needs no frame, even
    // if the user never taps View terminal again.
    assert(await evaluate(`el("read").click();
        !el("withdraw").hidden && !draftTicket && !reading && ` + hiddenText));
    assert(await evaluate(`const lastRead = screenReads;
        window.dispatchEvent(new Event("offline"));
        el("withdraw").hidden && !draftId && !el("replyTarget").textContent && ` + empty));
    await evaluate("window.dispatchEvent(new Event('online'))");
    await until(online + " && !el('withdraw').hidden");
    assert(await evaluate(`!reading && !draftTicket && el("compose").hidden &&
        el("replyTarget").textContent.includes(session.host) &&
        !document.body.textContent.includes("Review the tests") && ` + hiddenText));
    await evaluate("el('screen').scrollIntoView({block:'start'})");
    await capture("mobile-hidden-pending");
    await evaluate("el('sendDraft').click(); el('withdraw').click(); el('withdraw').click()");
    await until("el('replyState').textContent.includes('cancelled')");
    assert.deepEqual(await evaluate("replyCalls"), [["/draft", "Review the tests"], ["/withdraw-draft", null]]);
    assert(await evaluate("screenReads === lastRead && !draftTicket && !el('answer').value && " + hiddenText));
    await evaluate("window.fetch = replyFetch");
    await capture("mobile-hidden-cancelled");
    await openScreen();
    if (tunnel) {
        assert.equal(await tunnelReply("stop"), "stopped");
        // No simulated browser offline event. The next poll must detect the broken forward.
        await until("el('connection').textContent === 'Reconnecting' && " + empty);
        await capture("mobile-tunnel-interrupted");
    } else await network(true);
    await until("!el('retry').hidden && " + empty);
    assert(await evaluate(`!el("recovery").hidden && el("routeLabel").textContent === "Local port " + location.port &&
        el("routeHint").textContent.includes("SSH") && el("routeHint").textContent.includes(location.port) &&
        !el("routeHint").textContent.includes("tailnet") && !el("restartHint").textContent.includes("Scan")`));
    await capture("mobile-host-offline");
    // Let the ten-second terminal grant heartbeat expire on the listener.
    await sleep(2500);
    if (tunnel) assert.equal(await tunnelReply("restart"), "ready");
    else await network(false);
    await evaluate("el('retry').click()");
    await until(online);
    assert(await evaluate("el('screen').hidden && " + hiddenText));
    assert(await evaluate(`el("recovery").hidden && !el("routeLabel").textContent &&
        !el("routeHint").textContent && !el("restartHint").textContent`));
    assert.equal(await evaluate("el('device').textContent"), code);
    assert.equal(await evaluate("el('host').textContent"), hosts[0]);
    if (tunnel) await capture("mobile-tunnel-restored");
    writeFileSync(join(dir, "renew"), "");
    await send("Emulation.setDeviceMetricsOverride", { width: 320, height: 740, deviceScaleFactor: 2, mobile: true });
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await openScreen();
    await until("!el('reply').hidden && !el('compose').hidden");
    await evaluate("el('answer').focus()");
    await send("Input.insertText", { text: "Run the checkout tests again and summarize any remaining failures." });
    await evaluate("el('answer').blur(); el('screen').scrollIntoView({block: 'start'})");
    assert(await evaluate("el('answer').scrollWidth <= el('answer').clientWidth && !el('sendDraft').disabled"));
    await capture("mobile-terminal-light");
    await activate(1);
    await until(online);
    sessionId = tabs[0];
    await until("document.hidden && !el('answer').value && " + empty);
    await activate(0);
    await until(online);
    await openScreen();
    await until("!el('compose').hidden");
    // The host receives both operations but neither response reaches the UI.
    // Recover using status alone. Never retry the mutation or open a frame.
    await evaluate(`const originalFetch = window.fetch.bind(window);
        const interrupted = [];
        window.fetch = async (path, options) => {
            if (path === "/screen" || path === "/draft" || path === "/withdraw-draft") interrupted.push(path);
            const response = await originalFetch(path, options);
            if (path === "/draft" || path === "/withdraw-draft") {
                window.dispatchEvent(new Event("offline"));
                clearTimeout(timer);
                throw Error("lost acknowledgement");
            }
            return response;
        };
        el("answer").value = "One more check";
        validateDraft();
        el("sendDraft").click()`);
    await until("el('connection').textContent === 'Reconnecting' && " + empty);
    await evaluate("window.dispatchEvent(new Event('online'))");
    await until(online + " && !el('withdraw').hidden");
    assert(await evaluate("!draftTicket && !el('answer').value && el('replyHeading').textContent === 'Draft pending' && " + hiddenText));
    await evaluate("el('screen').scrollIntoView({block:'start'})");
    await capture("mobile-hidden-pending-light");
    await evaluate("el('withdraw').click()");
    await until("el('connection').textContent === 'Reconnecting' && " + empty);
    await evaluate("window.dispatchEvent(new Event('online'))");
    await until(online + " && !el('reply').hidden && el('replyState').textContent.includes('cancelled')");
    assert.deepEqual(await evaluate("interrupted"), ["/draft", "/withdraw-draft"]);
    assert(await evaluate("!draftId && el('withdraw').hidden && " + hiddenText));
    // Same view, new question. Status must retire the old result without
    // restoring permission to type or fetching any terminal contents.
    writeFileSync(join(dir, "next-question"), "");
    await until("screenGrant?.reply?.state === 'open' && el('reply').hidden");
    assert(await evaluate("!draftTicket && el('compose').hidden && !reading && " + hiddenText));
    assert.deepEqual(await evaluate("interrupted"), ["/draft", "/withdraw-draft"]);
    await evaluate("window.fetch = originalFetch");
    await openScreen();
    await until("!!draftTicket && !el('compose').hidden");
    await evaluate("el('answer').focus()");
    await send("Input.insertText", { text: "unsubmitted" });
    assert(await evaluate("el('answer').value === 'unsubmitted' && !el('sendDraft').disabled"));
    writeFileSync(join(dir, "revoke"), "");
    await until("el('identity').hidden && el('status').textContent.includes('Access ended') && " + empty);
    assert.equal(await evaluate("document.title"), "rmux · Agents");
    assert(await evaluate("!el('answer').value && el('reply').hidden && !el('host').textContent"));
    assert(await evaluate("el('access').hidden && !el('access').textContent"));
    await capture("mobile-access-ended");

    // A fresh pairing on the first listener has only seconds remaining.
    // Lose the connection before expiry. The tab must forget its key
    // without a 401, and later responses cannot restore its identity.
    await evaluate("el('pair').click()");
    await until("!el('code').hidden && el('code').textContent.length === 8");
    writeFileSync(join(dir, "code-0"), await evaluate("el('code').textContent"));
    await until(online);
    assert(await evaluate("el('access').classList.contains('soon')"));
    assert(await evaluate(`const originalEnd = session.access.mono;
        trackAccess(session, {mono:performance.now(), wall:Date.now()}, 3600000);
        session.access.mono === originalEnd`));
    await capture("mobile-access-ending");
    await network(true);
    await until("el('identity').hidden && el('status').textContent.includes('Access expired') && " + empty);
    assert(await evaluate("!session && el('retry').hidden && el('access').hidden && !el('device').textContent && !el('host').textContent"));
    await network(false);
    assert(await evaluate("!el('expired').hidden && el('pairing').hidden && el('invite').hidden && el('restart').textContent.includes('new port')"));
    await capture("mobile-access-expired");
    await activate(1);
    await until(online);
    assert.equal(await evaluate("el('host').textContent"), hosts[1]);
    assert.equal(await evaluate("document.querySelector('article strong').textContent"), "Claude");
    // The filter belongs to this tab and grant. Unchanged cards and keyboard
    // focus survive polling, while a disconnect clears even hidden counts.
    const swarm = join(dir, "swarm");
    writeFileSync(swarm, "active");
    await until("el('total').textContent === '6' && el('attentionCount').textContent === '3'");
    assert(await evaluate("el('jump').hidden && !el('jump').textContent"));
    await capture("mobile-all-light");
    await evaluate("el('attention').focus(); el('attention').click()");
    const visibleStates = "Array.from(document.querySelectorAll('article:not([hidden])'), a => a.dataset.state)";
    assert.deepEqual(await evaluate(visibleStates), ["Blocked", "Quiet", "Error"]);
    assert(await evaluate("el('attention').getAttribute('aria-pressed') === 'true' && el('allAgents').getAttribute('aria-pressed') === 'false'"));
    await capture("mobile-attention-light");
    await evaluate("const stableCard = el('agents').children[1]");
    writeFileSync(swarm, "resolved");
    await until("!el('caughtUp').hidden && el('attentionCount').textContent === '0'");
    assert.deepEqual(await evaluate(visibleStates), []);
    assert(await evaluate("stableCard === el('agents').children[1] && document.activeElement === el('attention')"));
    await capture("mobile-caught-up");
    writeFileSync(swarm, "active");
    await evaluate("window.dispatchEvent(new Event('offline'))");
    assert(await evaluate(empty));
    await evaluate("window.dispatchEvent(new Event('online'))");
    await until("el('attentionCount').textContent === '3'");
    assert.deepEqual(await evaluate(visibleStates), ["Blocked", "Quiet", "Error"]);
    await send("Emulation.setDeviceMetricsOverride", { width: 390, height: 740, deviceScaleFactor: 2, mobile: true });
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
    await capture("mobile-attention-dark");
    await evaluate("el('allAgents').click()");
    assert.deepEqual(await evaluate(visibleStates), ["Blocked", "Working", "Quiet", "Error", "Done", "Idle"]);
    await capture("mobile-all-dark");
    unlinkSync(swarm);
    await until(online);
    assert.deepEqual(await evaluate(visibleStates), ["Blocked"]);
    await send("Emulation.setDeviceMetricsOverride", { width: 320, height: 740, deviceScaleFactor: 2, mobile: true });
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    // Use the second host for an actual single-use task offer. A delayed
    // pre-confirmation status must not reactivate an already used control.
    writeFileSync(join(dir, "offer"), "");
    await until("!el('offerAction').hidden");
    assert.equal(await evaluate("el('offerLabel').textContent"), "Claude · Task #1 · Checkout review");
    assert(await evaluate("!document.body.innerText.includes('private prompt')"));
    await evaluate("el('offerAction').click(); el('offerAction').click()");
    assert(await evaluate("!el('offerConfirm').hidden && document.activeElement === el('offerBack')"));
    assert.equal(await evaluate("el('offerHost').textContent"), "Host " + hosts[1]);
    assert(await evaluate("!el('jump').hidden && el('jump').textContent === '1 needs attention'"));
    assert(await evaluate("!el('offerPrevious').getClientRects().length"));
    await capture("mobile-offer-light");
    assert(await evaluate(`el("jump").click();
        !el("offerConfirm").hidden && document.activeElement === el("attention") &&
        document.querySelector("article").getBoundingClientRect().bottom <= innerHeight`));
    await capture("mobile-jump-filtered");
    await evaluate("el('allAgents').click(); scrollTo(0,0)");
    assert(await evaluate(`window.dispatchEvent(new Event("offline"));
        el("jump").hidden && !el("jump").textContent && el("offer").hidden && !el("offerHost").textContent && !el("offerLabel").textContent`));
    await evaluate('window.dispatchEvent(new Event("online"))');
    await until("!el('offerAction').hidden");
    assert(await evaluate("el('offerConfirm').hidden && !el('offerAction').hidden"));
    await evaluate("el('offerConfirm').click()");
    assert(await evaluate("!el('offerAction').hidden && el('offerWithdraw').hidden"));
    // An expired confirmation cannot be sent immediately after waking.
    assert(await evaluate(`clearTimeout(timer);
        const hostNow = Date.now, hostFetch = window.fetch;
        let lateOffers = 0;
        window.fetch = () => { lateOffers++; throw Error(); };
        showOffer({...offer, seconds: 1}, clocks());
        el("offerAction").click();
        Date.now = () => hostNow() + 1500;
        el("offerConfirm").click();
        Date.now = hostNow; window.fetch = hostFetch;
        !lateOffers && el("offerConfirm").hidden && !el("offerLabel").textContent &&
        el("connection").textContent === "Connected"`));
    await evaluate("resume()");
    await until("!el('offerAction').hidden");
    // Spend the remaining offer lifetime in transit. Even a direct click
    // must not send an expired ticket while the timer is pending.
    assert(await evaluate(`clearTimeout(timer);
        showOffer({...offer, seconds: 1}, {mono:performance.now()-1000, wall:Date.now()-1000});
        el("offerAction").click();
        el("offerAction").hidden && !el("offerLabel").textContent`));
    await evaluate("resume()");
    await until("!el('offerAction').hidden");
    await send("Emulation.setDeviceMetricsOverride", { width: 390, height: 740, deviceScaleFactor: 2, mobile: true });
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
    await evaluate(`clearTimeout(timer);
        const originalFetch = window.fetch.bind(window);
        const calls = [];
        window.fetch = async (path, options) => {
            if (path === "/request" || path === "/withdraw") calls.push(path);
            const response = await originalFetch(path, options);
            if (path === "/status" && !window.releaseStatus) {
                await new Promise(resolve => window.releaseStatus = resolve);
            }
            return response;
        };
        el("offerAction").click();
        poll(session)`);
    await until("!!window.releaseStatus");
    await capture("mobile-offer-dark");
    await evaluate("el('offerConfirm').click(); el('offerConfirm').click()");
    await until("el('offerState').textContent.includes('Checking request')");
    await evaluate("window.releaseStatus()");
    await sleep(100);
    assert(await evaluate("el('offerConfirm').hidden && el('offerAction').hidden && el('offerWithdraw').hidden"));
    await until("el('connection').textContent === 'Connected' && !el('offerWithdraw').hidden");
    assert.deepEqual(await evaluate("calls"), ["/request"]);
    await capture("mobile-offer-pending");
    await evaluate("el('offerConfirm').click(); el('offerWithdraw').click(); el('offerWithdraw').click()");
    await until("el('offerState').textContent.includes('cancelled')");
    assert.deepEqual(await evaluate("calls"), ["/request", "/withdraw"]);
    await evaluate("resume()");
    await until("el('offerState').textContent.includes('cancelled')");
    assert(await evaluate("el('offerAction').hidden && el('offerWithdraw').hidden"));
    await capture("mobile-offer-cancelled");
    writeFileSync(join(dir, "offer"), "");
    await until("!el('offerAction').hidden");
    assert.equal(await evaluate("el('offerPrevious').textContent"), "Launch #1 · Cancelled");
    assert(await evaluate("el('offerPrevious').getClientRects().length > 0"));
    assert.equal(await evaluate("el('offerTitle').textContent"), "Launch request #2");
    // Lose the response after the host has accepted the request. Reconnect
    // to the pending request without sending it again.
    await evaluate(`const monitored = window.fetch;
        window.fetch = async (path, options) => {
            const response = await monitored(path, options);
            if (path === "/request" || path === "/withdraw") {
                window.dispatchEvent(new Event("offline"));
                clearTimeout(timer);
                throw Error("lost response");
            }
            return response;
        };
        el("offerAction").click(); el("offerConfirm").click()`);
    await until("el('connection').textContent === 'Reconnecting' && " + empty);
    await evaluate('window.dispatchEvent(new Event("online"))');
    await until("!el('offerWithdraw').hidden");
    assert.equal(await evaluate("el('offerTitle').textContent"), "Launch request #2");
    await evaluate("el('offerWithdraw').click()");
    await until("el('connection').textContent === 'Reconnecting' && " + empty);
    // A new offer for the same task arrives before the device returns.
    writeFileSync(join(dir, "offer"), "");
    await sleep(250);
    await evaluate('window.fetch = monitored; window.dispatchEvent(new Event("online"))');
    await until("!el('offerAction').hidden");
    assert.equal(await evaluate("el('offerPrevious').textContent"), "Launch #2 · Cancelled");
    assert.equal(await evaluate("el('offerTitle').textContent"), "Launch request #3");
    await evaluate("el('offerConfirm').click()");
    assert.deepEqual(await evaluate("calls"), ["/request", "/withdraw", "/request", "/withdraw"]);
    await capture("mobile-receipt-dark");
    await send("Emulation.setDeviceMetricsOverride", { width: 320, height: 740, deviceScaleFactor: 2, mobile: true });
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await capture("mobile-receipt-light");
    await evaluate("el('leave').click()");
    await until("el('identity').hidden && " + empty);
    await sleep(300);
    sessionId = undefined;
    const { targetId } = await send("Target.createTarget", { url: "about:blank" });
    const tab = await send("Target.attachToTarget", { targetId, flatten: true });
    tabs.push(tab.sessionId);
    await activate(2);
    await testDeviceAlerts({ send, evaluate, until, capture });
    if (tunnel) {
        assert(responsePorts.get(0) > 10 && responsePorts.get(1) > 10);
        console.log("Verified browser traffic over both SSH forwards", [...responsePorts.values()]);
    }
} finally {
    clearTimeout(watchdog);
    browser.kill();
    if (tunnel) tunnel.stdin.end();
}
