//! AppKit status item. Build menus on the main thread from cached metadata only.
//! AppKit callbacks send stable terminal IDs back to GPUI after menu tracking.
#![allow(unexpected_cfgs)]
use super::*;
use objc::{
    class,
    declare::ClassDecl,
    msg_send,
    runtime::{NO, Object, Sel, YES},
    sel, sel_impl,
};
use rmux_terminal::program_status::State;
use std::{ffi::CString, sync::OnceLock};

static PICKS: OnceLock<async_channel::Sender<u64>> = OnceLock::new();

extern "C" fn pick(_: &Object, _: Sel, sender: *mut Object) {
    let tag: isize = unsafe { msg_send![sender, tag] };
    if let Some(tx) = PICKS.get() {
        let _ = tx.try_send(tag as u64);
    }
}

#[derive(PartialEq, Default)]
struct Menu {
    pending: Vec<(String, u64)>,
    done: Vec<(String, u64)>,
    running: Vec<(String, u64)>,
    idle: usize,
}
// The lower-right pane carries the highest priority status. The silhouette
// and width stay constant so changes never push other menu items around.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Icon {
    Idle,
    Working,
    Done,
    Attention,
}

impl Icon {
    fn svg(self) -> String {
        let mark = match self {
            Self::Idle => r#"<rect x="10" y="9" width="8" height="7" rx="1"/>"#,
            Self::Working => r#"<path d="M10 11h2v4h-2zM13 9h2v6h-2zM16 12h2v3h-2z"/>"#,
            Self::Done => {
                r#"<path d="m11 12.5 2 2 4-5" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
            }
            Self::Attention => {
                r#"<rect x="13" y="8" width="2" height="5" rx="1"/><circle cx="14" cy="15" r="1"/>"#
            }
        };
        // Use a transparent cutout for the prompt so AppKit can tint the
        // entire template, including while the dropdown is highlighted.
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="16" viewBox="0 0 18 16">
            <path fill-rule="evenodd" d="M1 0h6q1 0 1 1v14q0 1-1 1H1q-1 0-1-1V1q0-1 1-1zM2 5l2.2 3L2 11l1.4 1L6.5 8 3.4 4z"/>
            <rect x="10" y="0" width="8" height="6" rx="1"/>{mark}</svg>"#
        )
    }

    fn image(self) -> *mut Object {
        let svg = self.svg();
        unsafe {
            let data: *mut Object =
                msg_send![class!(NSData), dataWithBytes:svg.as_ptr() length:svg.len()];
            let image: *mut Object = msg_send![class!(NSImage), alloc];
            let image: *mut Object = msg_send![image, initWithData:data];
            if image.is_null() {
                return msg_send![class!(NSImage), imageWithSystemSymbolName:string("terminal") accessibilityDescription:string("rmux Agents")];
            }
            let _: () = msg_send![image, setTemplate:YES];
            msg_send![image, autorelease]
        }
    }
}

impl Menu {
    fn icon(&self) -> Icon {
        if !self.pending.is_empty() {
            Icon::Attention
        } else if !self.done.is_empty() {
            Icon::Done
        } else if !self.running.is_empty() {
            Icon::Working
        } else {
            Icon::Idle
        }
    }

    fn summary(&self) -> String {
        let mut parts = vec!["rmux Agents".to_owned()];
        for (count, label) in [
            (self.pending.len(), "needing attention"),
            (self.done.len(), "completed"),
            (self.running.len(), "working"),
            (self.idle, "idle"),
        ] {
            if count > 0 {
                parts.push(format!("{count} {label}"));
            }
        }
        if parts.len() == 1 {
            parts.push("No active reports".into());
        }
        parts.join(" · ")
    }

    fn snapshot(cx: &App) -> Option<Self> {
        let prefs = cx.global::<Preferences>();
        if !prefs.agents_enabled || !prefs.agents_menu_bar {
            return None;
        }
        let mut menu = Self::default();
        let (window, owner) = cx.windows().into_iter().find_map(|w| {
            let root = w.downcast::<WorkspaceWindow>()?.read(cx).ok()?;
            (!root.benchmark).then_some((w, root))
        })?;
        owner.visit_agents(
            window,
            cx,
            |_, _, entry, tab_index, tab, pane, terminal, summary| {
                let record = &summary.record;
                let group = match record.state {
                    State::Blocked | State::Error => &mut menu.pending,
                    State::Done if prefs.agents_completed => &mut menu.done,
                    State::Done => return,
                    State::Working => &mut menu.running,
                    State::Idle => {
                        menu.idle += 1;
                        return;
                    }
                };
                let (badge, _) = pane_view::task_badge(record);
                let mut label = format!("{badge} · {}", entry.name);
                if let Some(name) = &tab.custom_title {
                    label.push_str(&format!(" / {name}"));
                } else if entry.workspace.read(cx).tabs.len() > 1 {
                    label.push_str(&format!(" / Tab {}", tab_index + 1));
                }
                if tab.terminals.len() > 1 {
                    label.push_str(&format!(" · Pane {}", pane + 1));
                }
                if !record.app.is_empty() {
                    label.push_str(&format!(" · {}", record.app));
                }
                group.push((
                    label.chars().filter(|c| !c.is_control()).take(76).collect(),
                    terminal.entity_id().as_u64(),
                ));
            },
        );
        Some(menu)
    }
}

pub(super) fn activate(id: u64, cx: &mut App) {
    let prefs = cx.global::<Preferences>();
    if !prefs.agents_enabled || !prefs.agents_menu_bar {
        return;
    }
    let active = cx.active_window();
    let mut windows = cx.windows();
    windows.sort_by_key(|w| Some(*w) != active);
    for w in windows {
        let Some(handle) = w.downcast::<WorkspaceWindow>() else {
            continue;
        };
        if handle
            .update(cx, |root, w, cx| {
                if root.benchmark {
                    return false;
                }
                if id == 0 {
                    if root.dashboard.is_none() {
                        root.toggle_dashboard(w, cx);
                    }
                } else {
                    let terminal = EntityId::from(id);
                    let Some((owner, _)) = root.automation_surface_target(terminal, cx) else {
                        return false;
                    };
                    if let Err(error) = root.focus_agent(owner, terminal, w, cx) {
                        root.show_startup_notice(format!("Agents — {error}"), cx);
                    }
                }
                activate_destination(w, cx);
                true
            })
            .unwrap_or(false)
        {
            break;
        }
    }
}

struct Item {
    bar: *mut Object,
    status: *mut Object,
    target: *mut Object,
    icon: Option<Icon>,
}
impl Drop for Item {
    fn drop(&mut self) {
        // Match the explicit ownership in new(). Menu targets are weak.
        unsafe {
            let _: () = msg_send![self.bar, removeStatusItem:self.status];
            let _: () = msg_send![self.status, release];
            let _: () = msg_send![self.target, release];
        }
    }
}
fn string(s: &str) -> *mut Object {
    let value = CString::new(s).unwrap_or_default();
    unsafe { msg_send![class!(NSString),stringWithUTF8String:value.as_ptr()] }
}
impl Item {
    fn new() -> Option<Self> {
        unsafe {
            let class = objc::runtime::Class::get("RMuxAgentMenuTarget").or_else(|| {
                let mut decl = ClassDecl::new("RMuxAgentMenuTarget", class!(NSObject))?;
                decl.add_method(
                    sel!(chooseAgent:),
                    pick as extern "C" fn(&Object, Sel, *mut Object),
                );
                Some(decl.register())
            })?;
            let bar: *mut Object = msg_send![class!(NSStatusBar), systemStatusBar];
            let status: *mut Object = msg_send![bar,statusItemWithLength:-1.0f64];
            if status.is_null() {
                return None;
            }
            // Keep the item alive when this refresh's autorelease pool drains.
            let _: *mut Object = msg_send![status, retain];
            let target: *mut Object = msg_send![class, new];
            Some(Self {
                bar,
                status,
                target,
                icon: None,
            })
        }
    }
    fn show(&mut self, data: &Menu) {
        unsafe {
            let button: *mut Object = msg_send![self.status, button];
            let icon = data.icon();
            if self.icon != Some(icon) {
                let _: () = msg_send![button, setImage:icon.image()];
                self.icon = Some(icon);
            }
            let summary = string(&data.summary());
            let _: () = msg_send![button, setToolTip:summary];
            let _: () = msg_send![button, setAccessibilityLabel:summary];
            let menu: *mut Object = msg_send![class!(NSMenu), new];
            let _: () = msg_send![menu,setAutoenablesItems:NO];
            let add = |text: &str, tag: Option<u64>| {
                let item: *mut Object = msg_send![class!(NSMenuItem), new];
                let _: () = msg_send![item,setTitle:string(text)];
                if let Some(id) = tag {
                    let _: () = msg_send![item,setTarget:self.target];
                    let _: () = msg_send![item,setAction:sel!(chooseAgent:)];
                    let _: () = msg_send![item,setTag:id as isize];
                    let _: () = msg_send![item,setEnabled:YES];
                } else {
                    let _: () = msg_send![item,setEnabled:NO];
                }
                let _: () = msg_send![menu,addItem:item];
                let _: () = msg_send![item, release];
            };
            add("Open Agents Dashboard", Some(0));
            for (label, rows) in [
                ("Needs attention", &data.pending),
                ("Completed", &data.done),
                ("Working", &data.running),
            ] {
                if rows.is_empty() {
                    continue;
                }
                let sep: *mut Object = msg_send![class!(NSMenuItem), separatorItem];
                let _: () = msg_send![menu,addItem:sep];
                add(&format!("{label}  ·  {}", rows.len()), None);
                for (name, tag) in rows.iter().take(12) {
                    add(name, Some(*tag));
                }
                if rows.len() > 12 {
                    add("Show all in dashboard…", Some(0));
                }
            }
            if data.idle > 0 {
                add(&format!("{} idle", data.idle), None);
            } else if data.pending.is_empty() && data.done.is_empty() && data.running.is_empty() {
                add("No active reports", None);
            }
            let _: () = msg_send![self.status,setMenu:menu];
            let _: () = msg_send![menu, release];
        }
    }
}

pub(crate) fn install(cx: &mut App) {
    let (tx, rx) = async_channel::bounded(8);
    if PICKS.set(tx).is_err() {
        return;
    }
    cx.spawn(async move |cx| {
        while let Ok(id) = rx.recv().await {
            if cx.update(|cx| activate(id, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    let journal = cx.global::<events::Journal>().clone();
    let (wake, settings) = async_channel::bounded(1);
    cx.observe_global::<Preferences>(move |_| {
        let _ = wake.try_send(());
    })
    .detach();
    cx.spawn(async move |cx| {
        let mut item = None;
        let mut previous = None;
        let mut updates = None;
        loop {
            let Ok(snapshot) = cx.update(|cx| Menu::snapshot(cx)) else {
                break;
            };
            if snapshot != previous {
                objc::rc::autoreleasepool(|| {
                    if let Some(data) = &snapshot {
                        if item.is_none() {
                            item = Item::new();
                        }
                        if let Some(handle) = &mut item {
                            handle.show(data);
                        }
                    } else {
                        item = None;
                    }
                });
                previous = snapshot;
            }
            // Leave the journal alone when the user has disabled the status item.
            if previous.is_none() {
                updates = None;
                if settings.recv().await.is_err() {
                    break;
                }
                continue;
            }
            let updates = updates.get_or_insert_with(|| journal.watch_agents());
            if futures_lite::future::race(updates.recv(), settings.recv())
                .await
                .is_err()
            {
                break;
            }
            cx.background_executor()
                .timer(std::time::Duration::from_millis(100))
                .await;
            let _ = updates.try_recv();
            let _ = settings.try_recv();
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{Icon, Menu};
    #[test]
    fn agent_menu_icon_prioritizes_attention_and_preserves_counts() {
        let mut menu = Menu::default();
        assert_eq!(menu.icon(), Icon::Idle);
        assert_eq!(menu.summary(), "rmux Agents · No active reports");
        menu.running.push(("private".into(), 1));
        assert_eq!(menu.icon(), Icon::Working);
        menu.done.push(("done".into(), 3));
        assert_eq!(menu.icon(), Icon::Done);
        menu.pending.push(("question".into(), 2));
        menu.pending.push(("error".into(), 4));
        menu.idle = 1;
        assert_eq!(menu.icon(), Icon::Attention);
        assert_eq!(
            menu.summary(),
            "rmux Agents · 2 needing attention · 1 completed · 1 working · 1 idle"
        );
        menu.pending.clear();
        assert_eq!(menu.icon(), Icon::Done);
    }
}
