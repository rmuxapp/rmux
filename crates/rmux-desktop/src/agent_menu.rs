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
impl Menu {
    fn title(&self) -> String {
        let mut title = "rmux".to_string();
        if !self.pending.is_empty() {
            title.push_str(&format!("  {}!", self.pending.len()));
        }
        if !self.done.is_empty() {
            title.push_str(&format!("  {}✓", self.done.len()));
        }
        if self.pending.is_empty() && self.done.is_empty() && !self.running.is_empty() {
            title.push_str(&format!("  {} running", self.running.len()));
        }
        title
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
            })
        }
    }
    fn show(&self, data: &Menu) {
        unsafe {
            let button: *mut Object = msg_send![self.status, button];
            let _: () = msg_send![button,setTitle:string(&data.title())];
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
                        if let Some(handle) = &item {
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
    use super::Menu;
    #[test]
    fn agent_menu_prioritizes_pending_and_done_counts() {
        let mut menu = Menu::default();
        menu.running.push(("private".into(), 1));
        assert_eq!(menu.title(), "rmux  1 running");
        menu.pending.push(("question".into(), 2));
        menu.done.push(("done".into(), 3));
        assert_eq!(menu.title(), "rmux  1!  1✓");
    }
}
