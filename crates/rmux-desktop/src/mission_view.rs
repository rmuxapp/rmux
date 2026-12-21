use super::*;
use geometry::{Plan, Rect};
use gpui::AnimationExt;

impl Rect {
    fn element(self) -> Div {
        div()
            .absolute()
            .left(px(self.0))
            .top(px(self.1))
            .w(px(self.2))
            .h(px(self.3))
            .overflow_hidden()
    }
}
fn count(n: usize, unit: &str) -> String {
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}
fn control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .h(px(29.))
        .px_2()
        .rounded_md()
        .cursor_pointer()
        .text_size(px(13.))
        .text_color(if selected {
            color::accent()
        } else {
            color::foreground()
        })
        .bg(if selected {
            color::selected()
        } else {
            color::elevated()
        })
        .hover(|s| s.bg(color::selected_hover()))
        .child(label)
}

impl WorkspaceWindow {
    fn mission_content(&self, plan: &Plan, preview: bool, cx: &mut Context<Self>) -> Div {
        let board = self.mission.as_ref().unwrap();
        let mut content = div().relative().w_full().flex_shrink_0().h(px(plan.height));
        for (project, r) in &plan.projects {
            let Some(first) = project.panes().next() else {
                continue;
            };
            let target = first.target.pane;
            let workspace = project.id;
            let counts = format!(
                "{} · {}",
                count(project.tabs.len(), "tab"),
                count(project.panes().count(), "pane")
            );
            let side = plan.side_label;
            let name = div()
                .id(("mission-project", project.id))
                .cursor_pointer()
                .hover(|s| s.text_color(color::accent()))
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .when(!side, |d| d.flex_1())
                .child(
                    div()
                        .w(px(4.))
                        .h(px(16.))
                        .flex_shrink_0()
                        .rounded_sm()
                        .bg(project
                            .color
                            .map(color::custom_border)
                            .unwrap_or_else(color::accent)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(15.))
                        .child(project.name.clone()),
                )
                .when(board.mode != Mode::Focus, |d| {
                    d.child(icons::icon("expand"))
                })
                .on_click(cx.listener(move |root, e: &ClickEvent, w, cx| {
                    if e.standard_click()
                        && let Some(m) = root.mission.as_mut()
                    {
                        if !project_contains(m, target) {
                            return;
                        }
                        if m.target().is_none_or(|t| t.workspace != workspace) {
                            m.choose(target)
                        }
                        if m.mode != Mode::Focus {
                            m.change_mode(Mode::Focus, true, cx);
                        }
                        m.focus.focus(w);
                        cx.notify();
                    }
                }));
            let header = div()
                .flex()
                .gap_2()
                .px_3()
                .when(side, |s| s.flex_col().w(px(172.)).pt_3())
                .when(!side, |s| s.items_center().h(px(40.)))
                .child(name)
                .when_some(
                    project.context.clone().filter(|_| side || r.2 > 420.),
                    |d, c| {
                        d.child(
                            div()
                                .max_w(px(132.))
                                .min_w_0()
                                .text_xs()
                                .truncate()
                                .text_color(color::muted())
                                .child(c),
                        )
                    },
                )
                .when(side || r.2 > 310., |d| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(color::muted())
                            .child(counts),
                    )
                });
            content = content.child(
                r.element()
                    .bg(color::elevated())
                    .rounded_lg()
                    .border_1()
                    .border_color(color::border())
                    .child(header),
            );
        }
        for (tab, r) in &plan.tabs {
            content = content.child(
                r.element().rounded_md().bg(color::hover()).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .h(px(31.))
                        .text_size(px(13.))
                        .child(icons::icon("terminal"))
                        .child(div().flex_1().truncate().min_w_0().child(tab.name.clone()))
                        .when(r.2 > 174., |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(color::muted())
                                    .child(count(tab.panes.len(), "pane")),
                            )
                        }),
                ),
            );
        }
        for (pane, r) in &plan.panes {
            let target = pane.target;
            let selected = Some(target.pane) == board.selected;
            let mut card = r
                .element()
                .id(("mission-pane", target.pane))
                .when(selected, |card| {
                    card.debug_selector(|| "mission-selected".into())
                })
                .rounded_md()
                .border_1()
                .border_color(if selected {
                    color::accent()
                } else {
                    color::border()
                })
                .bg(if selected {
                    color::selected()
                } else {
                    color::surface()
                })
                .cursor_pointer()
                .hover(|s| s.border_color(color::accent()).bg(color::selected_hover()))
                .px_2()
                .py_1()
                .flex()
                .flex_col()
                .on_click(cx.listener(move |root, e: &ClickEvent, w, cx| {
                    if e.standard_click() {
                        root.mission_open(target, w, cx);
                    }
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .flex_shrink_0()
                        .h(px(23.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(pane.title.clone()),
                        )
                        .when_some(pane.badge, |d, status| {
                            let tint = match status {
                                "Error" => color::danger(),
                                "Done" => color::success(),
                                "Working" => color::accent(),
                                _ if pane.waiting => color::warning(),
                                _ => color::muted(),
                            };
                            d.child(div().size(px(6.)).rounded_full().bg(tint)).when(
                                r.2 > 135.,
                                |d| {
                                    d.child(div().text_color(tint).text_size(px(11.)).child(status))
                                },
                            )
                        }),
                );
            if preview {
                let line_count = ((r.3 - 33.) / 16.).floor() as usize;
                let mut text = div()
                    .font_family(FONT_FAMILY)
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .text_color(color::foreground());
                for line in pane
                    .lines
                    .iter()
                    .skip(pane.lines.len().saturating_sub(line_count))
                {
                    text = text.child(div().truncate().child(line.clone()));
                }
                card = card.child(text);
            }
            content = content.child(card);
        }
        content
    }

    pub(in crate::window_view) fn mission_view(
        &mut self,
        sidebar_width: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefs = cx.global::<Preferences>();
        let previews = prefs.mission_control_previews && !prefs.agents_privacy;
        let width = f32::from(w.viewport_size().width)
            - if self.sidebar {
                sidebar_width + crate::sidebar_interaction::DIVIDER_WIDTH
            } else {
                0.
            };
        let height = f32::from(w.viewport_size().height);
        let board = self.mission.as_mut().unwrap();
        if !previews {
            for p in board
                .projects
                .iter_mut()
                .flat_map(|p| &mut p.tabs)
                .flat_map(|t| &mut t.panes)
            {
                if p.bytes.take().is_some() {
                    p.lines = Rc::default();
                }
            }
        }
        let board = self.mission.as_ref().unwrap();
        let plan = Plan::new(board, (width - 32.).max(90.), height, previews);
        let nav: Vec<_> = plan
            .panes
            .iter()
            .map(|(p, r)| (p.target.pane, *r))
            .collect();
        let mut grid = div()
            .id("mission-grid")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&board.scroll)
            .child(self.mission_content(&plan, previews, cx));
        if board.projects.is_empty() {
            grid = grid.child(div().p_3().text_sm().text_color(color::muted()).child(
                if board.attention {
                    "No matching panes need attention."
                } else {
                    "No matching terminals."
                },
            ));
        }
        let board = self.mission.as_mut().unwrap();
        board.nav = nav;
        if board.reveal {
            if let Some((_, r)) = board.nav.iter().find(|(id, _)| Some(*id) == board.selected) {
                let offset = -f32::from(board.scroll.offset().y);
                let viewport = f32::from(board.scroll.bounds().size.height);
                let visible = if viewport > 0. {
                    viewport
                } else {
                    (height - 170.).max(50.)
                };
                let next = if r.1 - 76. < offset {
                    (r.1 - 76.).max(0.)
                } else if r.1 + r.3 > offset + visible {
                    r.1 + r.3 - visible + 12.
                } else {
                    offset
                };
                board.scroll.set_offset(point(px(0.), px(-next)));
            }
            board.reveal = false;
        }
        let mut modes = div().flex().items_center().gap_1().flex_wrap();
        for (i, mode) in Mode::ALL.into_iter().enumerate() {
            let key = i + 1;
            modes = modes.child(
                control(("mission-mode", i), mode.name(), mode == board.mode)
                    .when(width >= 410., |button| {
                        button.gap(px(6.)).child(
                            crate::keycap::cap(key.to_string())
                                .debug_selector(move || format!("mission-key-{key}")),
                        )
                    })
                    .tooltip(move |_, cx| {
                        crate::keycap::tooltip(mode.name(), Some(key.to_string()), cx)
                    })
                    .on_click(cx.listener(move |root, e: &ClickEvent, w, cx| {
                        if e.standard_click()
                            && let Some(m) = root.mission.as_mut()
                        {
                            m.change_mode(mode, false, cx);
                            m.focus.focus(w);
                            cx.notify();
                        }
                    })),
            );
        }
        let waiting = board.panes().filter(|p| p.waiting).count();
        let stats = format!(
            "{} · {} · {}",
            count(board.projects.len(), "workspace"),
            count(board.projects.iter().map(|p| p.tabs.len()).sum(), "tab"),
            count(board.panes().count(), "pane")
        );
        let mut tools = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_wrap()
            .flex_shrink_0()
            .pb_3()
            .child(modes)
            .child(div().flex_1())
            .when(width > 660., |s| {
                s.child(div().text_xs().text_color(color::muted()).child(stats))
            })
            .child(
                control(
                    "mission-waiting",
                    if board.attention {
                        "Show all".into()
                    } else {
                        format!("{waiting} waiting")
                    },
                    board.attention,
                )
                .when(waiting > 0, |s| s.text_color(color::warning()))
                .on_click(cx.listener(|root, e: &ClickEvent, w, cx| {
                    if e.standard_click()
                        && let Some(m) = root.mission.as_mut()
                    {
                        m.attention = !m.attention;
                        m.focus.focus(w);
                        root.refresh_mission(w.window_handle(), true, cx);
                    }
                })),
            );
        if board.mode == Mode::Focus && board.projects.len() > 1 {
            let current = board.target().map(|t| t.workspace);
            let mut projects = div()
                .id("mission-focus-list")
                .overflow_x_scroll()
                .flex()
                .gap_1()
                .w_full();
            for project in &board.projects {
                let Some(first) = project.panes().next() else {
                    continue;
                };
                let id = first.target.pane;
                projects = projects.child(
                    control(
                        ("mission-focus", project.id),
                        project.name.clone(),
                        Some(project.id) == current,
                    )
                    .on_click(cx.listener(
                        move |root, e: &ClickEvent, w, cx| {
                            if e.standard_click()
                                && let Some(m) = root.mission.as_mut()
                                && project_contains(m, id)
                            {
                                m.choose(id);
                                m.focus.focus(w);
                                cx.notify();
                            }
                        },
                    )),
                );
            }
            tools = tools.child(projects);
        }
        let title = div()
            .flex_1()
            .min_w(px(90.))
            .truncate()
            .text_size(px(if width < 560. { 17. } else { 22. }))
            .font_weight(FontWeight::BOLD)
            .on_mouse_down(MouseButton::Left, |e, w, _| {
                if e.click_count == 2 {
                    w.zoom_window()
                } else {
                    window_geometry::drag_titlebar(w)
                }
            })
            .child("Mission Control");
        let search = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .h(px(32.))
            .rounded_md()
            .border_1()
            .border_color(if board.input.read(cx).focus.is_focused(w) {
                color::accent()
            } else {
                color::border()
            })
            .bg(color::elevated())
            .w(px(if width < 590. {
                (width - 34.).max(100.)
            } else {
                238.
            }))
            .child(icons::icon("search"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .child(board.input.clone()),
            );
        let scope = control(
            "mission-scope",
            if board.local {
                "This window ⇄"
            } else {
                "All windows ⇄"
            },
            false,
        )
        .on_click(cx.listener(|root, e: &ClickEvent, w, cx| {
            if e.standard_click()
                && let Some(m) = root.mission.as_mut()
            {
                m.local = !m.local;
                m.focus.focus(w);
                root.refresh_mission(w.window_handle(), true, cx);
            }
        }));
        let close = control("mission-close", "×", false)
            .text_size(px(19.))
            .on_click(cx.listener(|root, e: &ClickEvent, w, cx| {
                if e.standard_click() {
                    root.toggle_mission(w, cx)
                }
            }));
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .py_3()
            .flex_shrink_0()
            .flex_wrap()
            .when(!self.sidebar && cfg!(target_os = "macos"), |s| {
                s.child(div().flex_shrink_0().w(px(64.)).h(px(26.)))
            })
            .child(title);
        let mut search = Some(search);
        if width >= 590. {
            header = header.child(search.take().unwrap());
        }
        let header = header.child(scope).child(close);
        let foot = crate::keycap::guide(if board.stale {
            &[("", "Selection changed"), ("Enter", "Confirm new pane")]
        } else if !previews {
            &[("", "Previews hidden"), ("Enter", "Open"), ("Esc", "Back")]
        } else if board.mode == Mode::Focus && width >= 620. {
            &[
                ("PgUp / PgDn", "Workspace"),
                ("↑↓←→", "Navigate"),
                ("Enter", "Open"),
                ("Tab", "Views"),
                ("Esc", "Back"),
            ]
        } else if width < 620. {
            &[
                ("Tab", "Views"),
                ("/", "Search"),
                ("Enter", "Open"),
                ("Esc", "Back"),
            ]
        } else {
            &[
                ("↑↓←→", "Navigate"),
                ("Enter", "Open pane"),
                ("Space", "Focus"),
                ("Tab", "Cycle views"),
                ("/", "Search"),
                ("Esc", "Back"),
            ]
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color::background())
            .text_color(color::foreground())
            .key_context("MissionControl")
            .track_focus(&board.focus)
            .on_key_down(cx.listener(Self::mission_key))
            .px(px(16.))
            .child(header)
            .when_some(search, |s, field| s.child(div().pb_2().child(field)))
            .child(tools)
            .child(grid.with_animation(
                ("mission-transition", board.mode as usize),
                gpui::Animation::new(std::time::Duration::from_millis(115)),
                |d, delta| d.opacity(0.68 + delta * 0.32),
            ))
            .child(
                foot.py_2()
                    .flex_shrink_0()
                    .when(board.stale, |d| d.text_color(color::warning())),
            )
            .into_any_element()
    }
}

fn project_contains(board: &Overview, id: EntityId) -> bool {
    board.panes().any(|p| p.target.pane == id)
}
