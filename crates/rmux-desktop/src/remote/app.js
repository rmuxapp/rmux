"use strict";
const el = id => document.getElementById(id);
let session, timer, alertGrant;
const tail = location.protocol === "https:";
let invitation = location.hash.slice(1);
if (location.hash) history.replaceState(null, "", "/");
async function request(path, key, endpoint, view, ticket, body) {
    const headers = { "X-rmux": "1" };
    if (ticket) headers["X-Rmux-Ticket"] = ticket;
    if (view) headers["X-Rmux-View"] = view;
    if (endpoint) headers["X-Rmux-Push"] = endpoint;
    if (key) headers.Authorization = "Bearer " + key;
    return fetch(path, {
        method: "POST", headers, body, redirect: "error", cache: "no-store",
        credentials: "omit", signal: AbortSignal.timeout(5000)
    });
}
// Terminal text is fetched only after an explicit tap. A new grant or a
// reconnect always needs a fresh tap, even for the same numbered pane.
let screenGrant, reading = false, screenEpoch = 0, expiryTimer, fetchingScreen = false;
let draftId, draftTicket, replyTimer, replyVersion = 0;
// Never extend a grant by the time spent waiting for status or screen bytes.
// The deadline can only move earlier until a different grant is issued.
let grantUntil, frameUntil, grantTimer;
const frameLifetime = 6000;
// Browser timers and performance.now() may stop during suspension. Use
// both elapsed clocks and retire any status that outlives its request.
let snapshot, freshnessTimer, accessTimer;
function clocks() {
    return {mono: performance.now(), wall: Date.now()};
}
function deadline(start, ms, prior) {
    return {
        mono: Math.min(prior?.mono ?? Infinity, start.mono + ms),
        wall: Math.min(prior?.wall ?? Infinity, start.wall + ms)
    };
}
function timeLeft(end) {
    return end ? Math.min(end.mono - performance.now(), end.wall - Date.now()) : 0;
}
function countdown(id, ms) {
    const seconds = Math.ceil(ms / 1000);
    const text = seconds > 0
        ? Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0") + " left"
        : "";
    if (el(id).textContent !== text) el(id).textContent = text;
}
// The host owns this deadline. Charge the full round trip and never
// extend it on refresh, reconnect or a wall-clock adjustment.
function trackAccess(peer, start, ms) {
    if (!Number.isSafeInteger(ms) || ms < 0 || ms > 8 * 3600 * 1000) throw Error();
    peer.access = deadline(start, ms, peer.access);
    return checkAccess();
}
function checkAccess() {
    const end = session?.access;
    if (!end) return true;
    const left = timeLeft(end);
    if (left <= 0) {
        reset("Access expired. This tab has cleared its session.");
        el("pairing").hidden = el("invite").hidden = true;
        el("expired").hidden = false;
        el("restart").textContent = tail
            ? "Open Agents → Devices on the computer and scan a new Tailscale invitation."
            : "Start sharing in Agents → Devices on the computer. Update the SSH tunnel to the new port if needed, then open the new address.";
        return false;
    }
    const seconds = Math.ceil(left / 1000);
    const minutes = Math.floor(seconds / 60);
    const label = seconds <= 300 ? minutes + ":" + String(seconds % 60).padStart(2, "0")
        : minutes >= 60 ? Math.floor(minutes / 60) + "h " + minutes % 60 + "m" : minutes + "m";
    const node = el("access");
    node.hidden = !session.approved;
    node.classList.toggle("soon", seconds <= 300);
    const text = "Host access · " + label + " left";
    if (node.textContent !== text) node.textContent = text;
    clearTimeout(accessTimer);
    accessTimer = setTimeout(checkAccess, Math.min(left, seconds <= 300 ? 1000 : 30000));
    return true;
}
function statusExpired(start) {
    const wall = Date.now() - start.wall;
    return wall < 0 || wall >= frameLifetime || performance.now() - start.mono >= frameLifetime;
}
function checkStatus() {
    if (!checkAccess()) return false;
    if (!snapshot || !statusExpired(snapshot)) {
        // A short sleep can expire an individual action while the status
        // snapshot is still fresh. Check before every action and on each tick.
        if (!el("comparison").hidden) updateCode(session);
        if (offer?.id) {
            const left = timeLeft(offer.until);
            if (left <= 0) showOffer({state: "checking"});
            else countdown("offerTime", left);
        }
        if (screenGrant) {
            const left = timeLeft(grantUntil);
            if (left <= 0 || (frameUntil && timeLeft(frameUntil) <= 0)) clearScreen();
            else {
                countdown("remaining", left);
                if (draftId) {
                    const reply = screenGrant.reply;
                    const replyLeft = timeLeft(reply?.until);
                    if (replyLeft <= 0) replyPanel(reply);
                    else countdown("replyTime", replyLeft);
                }
            }
        }
        return true;
    }
    clearTimeout(timer);
    const peer = session = {...session};
    connection("Reconnecting", "offline");
    clearView("Status out of date. Checking this host again…");
    timer = setTimeout(() => poll(peer), 2000);
    return false;
}
function trackStatus(start) {
    snapshot = start;
    freshnessTimer ??= setInterval(checkStatus, 500);
}
function validateDraft() {
    const input = el("answer"), text = input.value;
    const bytes = new TextEncoder().encode(text).length;
    const counter = bytes + " / 512 bytes";
    if (el("replyBytes").textContent !== counter) el("replyBytes").textContent = counter;
    const error = bytes > 512 ? "Shorten the reply to 512 bytes."
        : /[\r\n]/.test(text) ? "Remove line breaks before sending."
        : text.trim() !== text ? "Remove spaces at the start or end."
        : /[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/u.test(text)
            ? "Use one line of plain text without control characters." : "";
    if (el("replyError").textContent !== error) el("replyError").textContent = error;
    el("replyError").hidden = !error;
    input.setAttribute("aria-invalid", String(!!error));
    el("sendDraft").disabled = !text || !!error;
    return !el("sendDraft").disabled;
}

function replyPanel(info, ticket = draftTicket) {
    clearTimeout(replyTimer);
    // Status alone can revoke a pending draft. Only a live frame with its
    // private ticket can open the editor, even after a short reconnect.
    const visible = info && (info.state !== "open" ||
        (reading && !el("output").hidden && ticket));
    const remaining = timeLeft(info?.until);
    const active = visible && info.id && Number.isFinite(remaining) && remaining > 0;
    const state = visible && info.id && !active ? "elapsed" : info?.state;
    if (!active || info.id !== draftId || state !== "open") el("answer").value = "";
    draftId = active ? info.id : undefined;
    draftTicket = active && state === "open" ? ticket : undefined;
    const heading = state === "pending" ? "Draft pending" : state === "open" ? "Reply request" : "Reply status";
    if (el("replyHeading").textContent !== heading) el("replyHeading").textContent = heading;
    const target = visible ? (reading ? screenGrant.label + "\n" : "") + "Host " + session.host : "";
    if (el("replyTarget").textContent !== target) el("replyTarget").textContent = target;
    el("reply").hidden = !visible;
    el("compose").hidden = !active || state !== "open";
    el("withdraw").hidden = !active || state !== "pending";
    countdown("replyTime", active ? remaining : 0);
    validateDraft();
    const messages = {
        open: "Desktop approval required. Never send secrets.",
        pending: "Waiting for desktop review. You can withdraw before approval.",
        sending: "Contacting the desktop…",
        checking: "Checking reply status with the desktop…",
        uncertain: "Unable to confirm. Checking reply status before you try again.",
        elapsed: "Reply window closed. Checking the desktop…",
        expired: "The reply request expired.",
        cancelled: "Reply cancelled.",
        changed: "The terminal changed. Nothing was pasted.",
        queued: "Paste queued on the desktop. No Enter key was sent."
    };
    const message = visible ? messages[state] || "" : "";
    if (el("replyState").textContent !== message) el("replyState").textContent = message;
    if (active) replyTimer = setTimeout(() => replyPanel(info), remaining);
}
async function propose(withdraw) {
    const peer = session, id = draftId, ticket = draftTicket, info = screenGrant?.reply;
    if (!checkStatus() || !peer || !id || id !== info?.id || document.hidden ||
        info.state !== (withdraw ? "pending" : "open")) return;
    if (!withdraw && (!ticket || !reading || el("output").hidden)) return;
    if (timeLeft(info.until) <= 0) return replyPanel(info);
    if (!withdraw && !validateDraft()) return;
    const text = withdraw ? "" : el("answer").value;
    // Invalidate older status polls and cached frames before sending.
    const version = ++replyVersion;
    screenGrant.reply = {state: "sending"};
    replyPanel(screenGrant.reply);
    let state = "uncertain";
    try {
        const result = withdraw
            ? await request("/withdraw-draft", peer.key, null, screenGrant.id, id)
            : await request("/draft", peer.key, null, null, ticket, text);
        if (result.ok) state = withdraw ? "cancelled" : "checking";
    } catch {
        // Only a fresh desktop status can resolve an interrupted submission.
    }
    if (peer !== session || version !== replyVersion) return;
    replyVersion++;
    screenGrant.reply = {state};
    replyPanel(screenGrant.reply);
}
el("answer").oninput = validateDraft;
el("sendDraft").onclick = () => propose(false);
el("withdraw").onclick = () => propose(true);

function hideScreen() {
    clearTimeout(expiryTimer);
    frameUntil = undefined;
    screenEpoch++;
    reading = false;
    replyPanel(screenGrant?.reply);
    fetchingScreen = false;
    el("output").hidden = true;
    el("output").textContent = "";
    el("screenHint").textContent = "Desktop controls input. Check your surroundings before viewing.";
    el("read").textContent = "View terminal";
    el("read").setAttribute("aria-expanded", "false");
}
function clearScreen() {
    screenGrant = undefined;
    hideScreen();
    clearTimeout(grantTimer);
    replyVersion++;
    grantUntil = undefined;
    el("remaining").textContent = "";
    el("screen").hidden = true;
    updateJump();
    el("screenTarget").textContent = "";
    el("screenHint").textContent = "";
}
function showScreen(info, start, version = replyVersion) {
    if (!info) return clearScreen();
    const replaced = screenGrant?.id !== info.id;
    if (replaced) clearScreen();
    grantUntil = deadline(start, info.seconds * 1000, grantUntil);
    const remaining = timeLeft(grantUntil);
    if (!Number.isFinite(remaining) || remaining <= 0) return clearScreen();
    clearTimeout(grantTimer);
    grantTimer = setTimeout(clearScreen, remaining);
    let reply = info.reply;
    const previous = screenGrant?.reply;
    if (!replaced && (version !== replyVersion || previous?.state === "sending")) {
        reply = previous;
    } else if (reply?.id) {
        const prior = reply.id === previous?.id ? previous.until : undefined;
        const until = deadline(start, reply.seconds * 1000, prior ?? grantUntil);
        reply = {...reply, until};
    }
    // Clear a replaced ticket immediately. A new question needs a fresh frame.
    if (previous?.id !== reply?.id || previous?.state !== reply?.state) replyPanel(null);
    screenGrant = {...info, reply};
    if (reply && (reply.state !== "open" || draftId)) replyPanel(reply);
    el("screen").hidden = false;
    updateJump();
    el("screenTarget").textContent = info.label;
    countdown("remaining", remaining);
    if (!reading) el("screenHint").textContent = "Desktop controls input. Check your surroundings before viewing.";
}
async function readScreen() {
    const peer = session, id = screenGrant?.id;
    if (!checkStatus() || !reading || !peer || !id || document.hidden || fetchingScreen) return;
    const start = clocks();
    fetchingScreen = true;
    const epoch = ++screenEpoch;
    const reply = screenGrant.reply;
    const current = () => epoch === screenEpoch && session === peer && !document.hidden;
    try {
        const result = await request("/screen", peer.key, null, id, reply?.id);
        if (!current()) return;
        if (!result.ok) return clearScreen();
        const text = await result.text();
        if (!checkStatus() || !current()) return;
        frameUntil = deadline(start, frameLifetime, grantUntil);
        const remaining = timeLeft(frameUntil);
        if (remaining <= 0) return clearScreen();
        clearTimeout(expiryTimer);
        expiryTimer = setTimeout(clearScreen, remaining);
        const output = el("output");
        output.hidden = result.status === 204;
        if (output.textContent !== text) output.textContent = text;
        // The status ID alone cannot submit a draft. A stale screen request
        // must never arm the editor for a replacement question.
        const ticket = result.headers.get("X-Rmux-Reply");
        if (reply?.id === screenGrant.reply?.id && reply?.state === screenGrant.reply?.state) {
            replyPanel(screenGrant.reply, ticket);
        }
        el("screenHint").textContent = output.hidden
            ? "Paused · Waiting for the live screen"
            : "Live · Swipe to inspect";
    } catch {
        if (current()) clearScreen();
    } finally {
        if (current()) fetchingScreen = false;
    }
}
el("read").onclick = () => {
    if (reading) return hideScreen();
    if (!checkStatus() || !screenGrant) return;
    reading = true;
    el("read").textContent = "Hide terminal";
    el("read").setAttribute("aria-expanded", "true");
    el("screenHint").textContent = "Loading visible text…";
    readScreen();
};

// A delayed status response must never restore a consumed confirmation.
// The desktop is authoritative. After a mutation, wait for a fresh poll.
let offer, confirming = false, submitting, offerVersion = 0, offerTimer;
function showOffer(next, start) {
    clearTimeout(offerTimer);
    if (!next) {
        submitting = undefined;
        offerVersion++;
    }
    if (next?.id !== offer?.id || next?.state !== "open") confirming = false;
    if (next?.id) {
        const previous = offer?.id === next.id ? offer.until : undefined;
        const until = deadline(start, next.seconds * 1000, previous);
        next = { ...next, until };
        const remaining = timeLeft(until);
        if (Number.isFinite(remaining) && remaining > 0) {
            offerTimer = setTimeout(() => showOffer({state: "checking"}), remaining);
        } else {
            next = {state: "checking"};
            confirming = false;
        }
    }
    offer = next;
    renderOffer();
}
function renderOffer() {
    const next = offer;
    el("offer").hidden = !next;
    updateJump();
    el("offerLabel").textContent = next?.label || "";
    el("offerLabel").hidden = !next?.label;
    countdown("offerTime", timeLeft(next?.until));
    const open = next?.state === "open", pending = next?.state === "pending";
    el("offerAction").hidden = !open || confirming || !!submitting;
    el("offerWithdraw").hidden = !pending || !!submitting;
    el("offerConfirm").hidden = !open || !confirming || !!submitting;
    el("offerBack").hidden = !confirming || !!submitting;
    el("offerHost").hidden = !confirming;
    el("offerHost").textContent = confirming ? "Host " + session.host : "";
    el("offerTitle").textContent = !next ? "" : next.action ? next.action + " request" + (next.number ? " #" + next.number : "") : "Device request";
    const previous = next?.previous;
    const outcome = {
        started: "Workspace opened",
        cancelled: "Cancelled",
        expired: "Expired",
        failed: "Startup unconfirmed. Check the desktop before retrying."
    }[previous?.state];
    const receipt = outcome ? `${previous.action} #${previous.number} · ${outcome}` : "";
    if (el("offerPrevious").textContent !== receipt) el("offerPrevious").textContent = receipt;
    el("offerPrevious").hidden = !receipt;
    const messages = {
        open: confirming ? "Check the host and target. Someone at the desktop must approve this request."
            : "Open a background workspace on the paired desktop with approval.",
        pending: "Waiting for desktop approval. You can withdraw before approval.",
        starting: "Approved. Preparing a workspace…",
        started: "Workspace opened on the desktop.",
        cancelled: "Request cancelled. Nothing started.",
        expired: "Offer expired. Ask for a new offer on the desktop.",
        checking: "Checking request status with the desktop…",
        uncertain: "Unable to confirm. Checking the desktop before you try again.",
        failed: "Unable to confirm startup. Check the desktop before retrying."
    };
    const msg = submitting ? "Contacting the desktop…" : messages[next?.state] || "";
    if (el("offerState").textContent !== msg) el("offerState").textContent = msg;
}
el("offerAction").onclick = () => {
    if (!checkStatus() || !offer?.id || offer.state !== "open" || !session || document.hidden || submitting || confirming) return;
    if (timeLeft(offer.until) <= 0) return showOffer({state: "checking"});
    confirming = true;
    renderOffer();
    el("offerBack").focus({preventScroll: true});
};
el("offerBack").onclick = () => {
    confirming = false;
    renderOffer();
    el("offerAction").focus({preventScroll: true});
};
async function sendOffer(withdraw) {
    if (!checkStatus() || !offer?.id || !session || document.hidden || submitting ||
        offer.state !== (withdraw ? "pending" : "open")) return;
    if (timeLeft(offer.until) <= 0) return showOffer({state: "checking"});
    if (!withdraw && !confirming) return;
    const peer = session, id = offer.id;
    const version = ++offerVersion;
    submitting = version;
    confirming = false;
    renderOffer();
    let state = "uncertain";
    try {
        const response = await request(withdraw ? "/withdraw" : "/request", peer.key, null, null, id);
        if (response.ok) state = withdraw ? "cancelled" : "checking";
    } catch {
        // A missing response cannot tell us whether the host received the request.
    }
    if (session !== peer || submitting !== version) return;
    submitting = undefined;
    offerVersion++;
    showOffer({state, action: offer?.action, number: offer?.number, previous: offer?.previous});
}
el("offerConfirm").onclick = () => sendOffer(false);
el("offerWithdraw").onclick = () => sendOffer(true);

function connection(label, state = "waiting") {
    const badge = el("connection");
    badge.textContent = label;
    if (session) badge.dataset.state = state;
    else delete badge.dataset.state;
}
function clearCode() {
    el("comparison").hidden = el("code").hidden = true;
    el("code").textContent = el("codeTime").textContent = "";
}
function updateCode(peer) {
    const remaining = timeLeft(peer.pending);
    if (remaining <= 0) {
        // The host may already have approved the request. Wait for status
        // without showing an expired code or assuming the grant succeeded.
        clearCode();
        connection("Checking approval");
        el("status").textContent = "Waiting for the host to confirm access…";
        return;
    }
    connection("Awaiting approval");
    const hint = "Compare this code in Agents → Devices on your computer.";
    if (el("status").textContent !== hint) el("status").textContent = hint;
    if (el("code").textContent !== peer.code) el("code").textContent = peer.code;
    countdown("codeTime", remaining);
    el("comparison").hidden = el("code").hidden = false;
}
function showRecovery() {
    connection("Offline", "offline");
    clearView("Automatic retries paused. Check the connection, then try again.");
    el("routeLabel").textContent = tail ? "Tailscale" : "Local port " + location.port;
    el("routeHint").textContent = tail
        ? "Check that both devices are connected to the same tailnet and sharing is still on."
        : "If you use SSH, reopen the tunnel with port " + location.port + " on both ends.";
    el("restartHint").textContent = tail
        ? "Sharing ended? Scan a new code in Agents → Devices."
        : "Sharing ended? Start pairing in Agents → Devices and check the new port.";
    el("recovery").hidden = el("retry").hidden = false;
}
function clearView(message) {
    el("recovery").hidden = el("retry").hidden = true;
    el("routeLabel").textContent = el("routeHint").textContent = el("restartHint").textContent = "";
    clearInterval(freshnessTimer);
    freshnessTimer = snapshot = undefined;
    clearScreen();
    showOffer(null);
    showAlerts(null);
    el("status").textContent = message;
    el("agents").replaceChildren();
    el("filters").hidden = el("caughtUp").hidden = true;
    el("total").textContent = el("attentionCount").textContent = "";
    updateJump();
    clearCode();
}
function reset(message) {
    clearTimeout(timer);
    clearTimeout(accessTimer);
    el("expired").hidden = true;
    el("access").hidden = true;
    el("access").textContent = "";
    session = undefined;
    clearView(message);
    connection("Devices");
    document.title = "rmux · Agents";
    el("host").textContent = el("device").textContent = "";
    el("deviceLabel").hidden = el("identity").hidden = true;
    el("invite").hidden = !tail;
    el("pairing").hidden = tail;
    el("leave").hidden = true;
}
function item(tag, text) {
    const node = document.createElement(tag);
    node.textContent = text;
    return node;
}
// Match the desktop's push categories. Keep only the filter preference
// on the grant. All report data lives in the list cleared by clearView.
function needsAttention(state) {
    return state === "Blocked" || state === "Error" || state === "Quiet";
}
function applyFilter() {
    const only = !!session?.attentionOnly;
    el("allAgents").setAttribute("aria-pressed", String(!only));
    el("attention").setAttribute("aria-pressed", String(only));
    let count = 0;
    const list = el("agents");
    for (const card of list.children) {
        const attention = needsAttention(card.dataset.state);
        if (attention) count++;
        card.hidden = only && !attention;
    }
    const total = list.childElementCount;
    el("filters").hidden = !total && !only;
    el("total").textContent = total;
    const badge = el("attentionCount");
    if (badge.textContent !== String(count)) badge.textContent = count;
    updateJump();
    el("caughtUp").hidden = !only || count !== 0;
    const message = (total || "No") + (total === 1 ? " live agent" : " live agents") +
        " · " + (only ? count + " shown" : "This window");
    if (el("status").textContent !== message) el("status").textContent = message;
}
// Offers and shared terminals can push the entire list below the fold.
// Only a deliberate tap should move focus, even as new reports arrive.
function updateJump() {
    const count = Number(el("attentionCount").textContent);
    const jump = el("jump");
    jump.hidden = !count || (el("screen").hidden && el("offer").hidden);
    const text = jump.hidden ? "" : count + (count === 1 ? " needs attention" : " need attention");
    if (jump.textContent !== text) jump.textContent = text;
}
el("jump").onclick = () => {
    if (el("jump").hidden || !filterAgents(true)) return;
    el("attention").focus({preventScroll: true});
    el("filters").scrollIntoView({block: "start"});
};
function filterAgents(only) {
    if (!session || document.hidden || !snapshot || !checkStatus()) return;
    session.attentionOnly = only;
    applyFilter();
    return true;
}
el("allAgents").onclick = () => filterAgents(false);
el("attention").onclick = () => filterAgents(true);

function render(reports) {
    connection("Connected", "online");
    clearCode();
    const list = el("agents");
    for (const [index, r] of reports.entries()) {
        const label = "Workspace " + r.workspace + " · Tab " + r.tab + " · Pane " + r.pane;
        const progress = Number.isInteger(r.progress) ? r.progress : null;
        const previous = list.children[index];
        const percent = progress === null ? "" : " · " + progress + "%";
        const status = r.state + percent;
        if (previous && previous.dataset.state === r.state &&
            previous.querySelector("strong").textContent === r.provider &&
            previous.querySelector("span").textContent === status &&
            previous.querySelector("small").textContent === label) continue;
        const card = document.createElement("article");
        card.dataset.state = r.state;
        const row = document.createElement("div");
        row.className = "row";
        row.append(item("strong", r.provider), item("span", status));
        card.append(row, item("small", label));
        if (progress !== null) {
            const bar = document.createElement("progress");
            bar.max = 100;
            bar.value = progress;
            bar.setAttribute("aria-label", r.provider + " progress");
            card.append(bar);
        }
        if (previous) previous.replaceWith(card);
        else list.append(card);
    }
    while (list.childElementCount > reports.length) list.lastElementChild.remove();
    applyFilter();
}
async function poll(peer) {
    if (peer !== session || document.hidden || !checkStatus()) return;
    try {
        const start = clocks();
        const version = offerVersion, replyAtRequest = replyVersion;
        const result = await request("/status", peer.key);
        if (peer !== session || document.hidden) return;
        if (result.status === 401) return reset(peer.approved || tail
            ? "Access ended. Pair again on your computer."
            : "Request declined or expired. Start a new pairing in Agents → Devices.");
        if (!checkStatus()) return;
        if (statusExpired(start)) throw Error();
        if (result.status !== 200 && result.status !== 202) throw Error();
        const data = await result.json();
        if (peer !== session || document.hidden || !checkStatus()) return;
        if (statusExpired(start)) throw Error();
        if (peer.host !== data.host) return reset("Host changed. Pair again.");
        if (result.status === 202) {
            if (peer.approved || tail || !Number.isSafeInteger(data.pendingMs) ||
                data.pendingMs < 0 || data.pendingMs > 120000) throw Error();
            peer.pending = deadline(start, data.pendingMs, peer.pending);
            updateCode(peer);
            trackStatus(start);
        } else {
            peer.pending = undefined;
            peer.approved = true;
            if (!trackAccess(peer, start, data.accessMs)) return;
            trackStatus(start);
            el("device").textContent = peer.code;
            el("deviceLabel").hidden = false;
            render(data.reports);
            if (!submitting && version === offerVersion) showOffer(data.dispatch, start);
            showAlerts(data.alerts);
            showScreen(data.view, start, replyAtRequest);
            if (reading) readScreen();
        }
        peer.failures = 0;
    } catch {
        if (peer !== session || document.hidden) return;
        peer.failures = (peer.failures || 0) + 1;
        if (peer.failures >= 5) {
            showRecovery();
            return;
        }
        connection("Reconnecting", "offline");
        clearView("Host unavailable. Retrying this connection…");
    }
    if (peer === session && !document.hidden) timer = setTimeout(() => poll(peer), 2000);
}
async function pair(secret) {
    el("invite").hidden = true;
    el("pair").disabled = true;
    try {
        const start = clocks();
        const response = await request(tail ? "/claim" : "/pair", secret);
        if (tail && response.status === 403) {
            return reset("Invitation declined. Press P in Agents → Devices on the computer for a fresh code.");
        }
        if (!response.ok) throw Error();
        session = await response.json();
        // Bound the in-memory credential even if the first status poll fails.
        // A tunnel pairing is still pending until the desktop approves it.
        if (!trackAccess(session, start, session.hostMs)) return;
        document.title = "rmux · " + session.host;
        el("host").textContent = session.host;
        el("identity").hidden = false;
        connection("Connecting");
        el("pairing").hidden = true;
        el("leave").hidden = false;
        poll(session);
    } catch {
        reset(tail
            ? "Connection interrupted. Check Tailscale on both devices. Press P in Agents → Devices for a new code, then scan it or paste the link here."
            : "Unable to pair. Check your tunnel and start pairing in Agents → Devices.");
    } finally {
        el("pair").disabled = false;
    }
}
if (tail) {
    reset("Scan a new code from Agents → Devices.");
    el("invite").onsubmit = event => {
        event.preventDefault();
        if (session || el("invite").hidden || el("pair").disabled) return;
        const value = el("link").value.trim();
        el("link").value = "";
        const prefix = location.origin + "/#";
        if (value.startsWith(prefix) && /^[a-f0-9]{64}$/.test(value.slice(prefix.length))) {
            pair(value.slice(prefix.length));
        } else reset("Use a new invitation for this exact host and port.");
    };
    if (/^[a-f0-9]{64}$/.test(invitation)) {
        clearView("Connecting over Tailscale…");
        pair(invitation);
    }
} else {
    clearView("Pair with the window showing this port. Use a trusted SSH tunnel.");
    el("pair").onclick = () => pair();
}
invitation = "";
el("leave").onclick = () => {
    const peer = session;
    reset("Disconnected. Revoke the device on your computer if the connection was offline.");
    if (peer) request("/disconnect", peer.key).catch(() => {});
};
el("retry").onclick = () => {
    if (!session || document.hidden || el("retry").hidden) return;
    connection("Reconnecting");
    clearView("Checking access…");
    session = {...session, failures: 0};
    poll(session);
};
function pause() {
    el("link").value = "";
    if (!session) return;
    clearTimeout(timer);
    // Invalidate old responses before suspending, including back/forward cache.
    session = {...session};
    if (el("retry").hidden) {
        connection("Paused");
        clearView("Paused");
    }
}
function resume() {
    if (!session || document.hidden || !checkAccess() || !el("retry").hidden) return;
    clearTimeout(timer);
    session = {...session};
    connection("Connecting");
    clearView("Checking access…");
    poll(session);
}
// A disconnect can precede a failed poll. Invalidate in-flight responses
// right away, but keep the same device and the bounded retry policy.
window.addEventListener("offline", () => {
    if (!session || document.hidden || !checkAccess() || !el("retry").hidden) return;
    clearTimeout(timer);
    session = {...session};
    connection("Reconnecting", "offline");
    clearView("Connection lost. Retrying this host…");
    const peer = session;
    timer = setTimeout(() => poll(peer), 2000);
});
window.addEventListener("online", () => {
    if (el("connection").dataset.state === "offline") resume();
});
document.addEventListener("visibilitychange", () => document.hidden ? pause() : resume());
window.addEventListener("pagehide", pause);
window.addEventListener("pageshow", event => { if (event.persisted) resume(); });

// Keep the operation tied to one desktop approval through status polls.
// Losing contact or receiving a different public key retires that approval.
function showAlerts(info) {
    const toggle = el("toggle");
    if (!tail || !info?.public || !session || document.hidden) {
        alertGrant = undefined;
        el("alerts").hidden = true;
        toggle.onclick = null;
        el("notice").textContent = "";
        return;
    }
    if (alertGrant?.public !== info.public) {
        alertGrant = { public: info.public, busy: false, error: "" };
    }
    const grant = alertGrant;
    grant.info = info;
    el("alerts").hidden = false;
    const supported = "Notification" in window && "serviceWorker" in navigator && "PushManager" in window;
    toggle.hidden = !supported && !info.active;
    toggle.disabled = grant.busy;
    toggle.textContent = grant.busy ? grant.progress : info.active ? "Turn off alerts" : "Enable alerts";
    const notice = grant.error || (info.active
        ? "On for this device until sharing ends. Closing this tab leaves alerts on."
        : !supported ? "Use a Web Push browser. On iPhone, add this page to the Home Screen, open it there and paste a fresh invitation."
        : info.failed ? "Delivery failed. Enable alerts again to retry."
        : "Get a generic notification for blocked, quiet or failed agents. Your browser’s push service sees the timing and host IP. No agent details are sent.");
    if (el("notice").textContent !== notice) el("notice").textContent = notice;
    toggle.onclick = () => toggleAlerts(grant);
}
function matchesSubscription(subscription, grant) {
    const key = subscription?.options?.applicationServerKey;
    return key && btoa(String.fromCharCode(...new Uint8Array(key)))
        .replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "") === grant.public;
}
async function toggleAlerts(grant) {
    const peer = session;
    const current = () => peer && peer === session && alertGrant === grant && !document.hidden && checkStatus();
    if (!current() || grant.busy) return;
    const disabling = grant.info.active;
    grant.busy = true;
    grant.error = "";
    grant.progress = disabling ? "Turning off alerts…" : "Enabling alerts…";
    showAlerts(grant.info);
    let created;
    try {
        if (disabling) {
            if (!(await request("/mute", peer.key, null, null, grant.public)).ok) throw Error();
            if (!current()) return;
            grant.info.active = grant.info.failed = false;
            const registration = await navigator.serviceWorker?.getRegistration().catch(() => null);
            if (!current()) return;
            const subscription = await registration?.pushManager?.getSubscription().catch(() => null);
            if (current() && matchesSubscription(subscription, grant)) {
                await subscription.unsubscribe().catch(() => {});
            }
        } else {
            const permission = await Notification.requestPermission();
            if (!current()) return;
            if (permission !== "granted") {
                grant.error = "Notifications are off. Check this site’s browser permissions.";
                return;
            }
            await navigator.serviceWorker.register("/worker.js");
            if (!current()) return;
            const registration = await navigator.serviceWorker.ready;
            if (!current()) return;
            const old = await registration.pushManager.getSubscription();
            if (!current()) return;
            let subscription = old;
            if (!matchesSubscription(old, grant)) {
                if (old && !window.confirm("Replace the existing push subscription for this address? Other tabs using it will stop receiving alerts.")) return;
                if (!current()) return;
                if (old && !(await old.unsubscribe())) throw Error();
                if (!current()) return;
                const bytes = atob(grant.public.replace(/-/g, "+").replace(/_/g, "/") + "=");
                created = await registration.pushManager.subscribe({
                    userVisibleOnly: true, applicationServerKey: Uint8Array.from(bytes, c => c.charCodeAt(0))
                });
                subscription = created;
            }
            if (!current() || !(await request("/alerts", peer.key, subscription.endpoint, null, grant.public)).ok) throw Error();
            if (!current()) return;
            grant.info.active = true;
            grant.info.failed = false;
        }
    } catch {
        if (created) await created.unsubscribe().catch(() => {});
        grant.error = "Could not change alerts. Check your connection and browser support.";
    } finally {
        grant.busy = false;
        if (current()) showAlerts(grant.info);
    }
}
