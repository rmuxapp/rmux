"use strict";
// No application data, credentials or cached dashboard in the worker.
self.addEventListener("push", event => {
    event.waitUntil(self.registration.showNotification("rmux", {
        body: "An agent needs attention. Open Devices to check its status.",
        tag: "rmux-attention"
    }));
});
self.addEventListener("notificationclick", event => {
    event.notification.close();
    event.waitUntil((async () => {
        const tabs = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
        const page = tabs.find(tab => tab.url === self.location.origin + "/");
        if (page) return page.focus();
        return self.clients.openWindow("/");
    })());
});
