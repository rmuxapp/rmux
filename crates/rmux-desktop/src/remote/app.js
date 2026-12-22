"use strict";
const el = id => document.getElementById(id);
let session, timer;
const tail = location.protocol === "https:";
let invitation = location.hash.slice(1);
if (location.hash) history.replaceState(null, "", "/");
async function request(path, key) {
    const headers = { "X-rmux": "1" };
    if (key) headers.Authorization = "Bearer " + key;
    return fetch(path, {
        method: "POST", headers, redirect: "error", cache: "no-store",
        credentials: "omit", signal: AbortSignal.timeout(5000)
    });
}
function clearView(message) {
    el("status").textContent = message;
    el("agents").replaceChildren();
    el("code").hidden = true;
    el("code").textContent = "";
}
function reset(message) {
    clearTimeout(timer);
    session = undefined;
    clearView(message);
    el("host").textContent = "Devices";
    el("pairing").hidden = tail;
    el("leave").hidden = true;
}
function item(tag, text) {
    const node = document.createElement(tag);
    node.textContent = text;
    return node;
}
function render(reports) {
    clearView("Connected · Read only · " + (reports.length || "No") +
        (reports.length === 1 ? " live agent" : " live agents"));
    for (const r of reports) {
        const card = document.createElement("article");
        card.dataset.state = r.state;
        const row = document.createElement("div");
        row.className = "row";
        const percent = Number.isInteger(r.progress) ? " · " + r.progress + "%" : "";
        row.append(item("strong", r.provider), item("span", r.state + percent));
        card.append(row, item("small", "Workspace " + r.workspace + " · Tab " + r.tab + " · Pane " + r.pane));
        if (percent) {
            const bar = document.createElement("progress");
            bar.max = 100;
            bar.value = r.progress;
            bar.setAttribute("aria-label", r.provider + " progress");
            card.append(bar);
        }
        el("agents").append(card);
    }
}
async function poll(peer) {
    if (peer !== session || document.hidden) return;
    try {
        const result = await request("/status", peer.key);
        if (peer !== session || document.hidden) return;
        if (result.status === 401) return reset("Access ended. Pair again on your computer.");
        if (result.status === 200 || result.status === 202) peer.failures = 0;
        if (result.status === 202) {
            clearView("Compare this code with Agents → Devices before approving.");
            el("code").textContent = peer.code;
            el("code").hidden = false;
        } else {
            if (result.status !== 200) throw Error();
            const data = await result.json();
            if (peer !== session || document.hidden) return;
            if (peer.host !== data.host) return reset("Host changed. Pair again.");
            render(data.reports);
        }
    } catch {
        if (peer !== session || document.hidden) return;
        peer.failures = (peer.failures || 0) + 1;
        if (peer.failures >= 5) return reset("Host unavailable. Check your connection and pair again.");
        clearView("Disconnected · Retrying this host…");
    }
    if (peer === session && !document.hidden) timer = setTimeout(() => poll(peer), 2000);
}
async function pair(secret) {
    el("pair").disabled = true;
    try {
        const response = await request(tail ? "/claim" : "/pair", secret);
        if (!response.ok) throw Error();
        session = await response.json();
        el("host").textContent = tail ? "Device " + session.code : "Host " + session.host;
        el("pairing").hidden = true;
        el("leave").hidden = false;
        poll(session);
    } catch {
        reset(tail ? "Code expired or already used. Scan a new code from Devices." : "Unable to pair. Check your tunnel and start pairing in Agents → Devices.");
    } finally {
        el("pair").disabled = false;
    }
}
if (tail) {
    reset("Scan a new code from Agents → Devices.");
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
document.addEventListener("visibilitychange", () => {
    if (!session) return;
    clearTimeout(timer);
    if (document.hidden) clearView("Paused");
    else {
        // Discard any in-flight reply from the previous visible page.
        session = {...session};
        poll(session);
    }
});
