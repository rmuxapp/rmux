//! Shared order for the dashboard buttons and their view-local shortcuts.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Filter {
    All,
    Attention,
    Working,
    Done,
}

impl Filter {
    pub(super) const OPTIONS: [(Self, &'static str); 4] = [
        (Self::All, "All"),
        (Self::Attention, "Needs attention"),
        (Self::Working, "Working"),
        (Self::Done, "Done"),
    ];

    pub(super) fn shortcut(
        key: &str,
        shift: bool,
        current: usize,
        completed: bool,
    ) -> Option<Self> {
        let count = Self::OPTIONS.len() - usize::from(!completed);
        let index = match key {
            "tab" => (current + if shift { count - 1 } else { 1 }) % count,
            "1" | "2" | "3" | "4" if !shift => usize::from(key.as_bytes()[0] - b'1'),
            _ => return None,
        };
        (index < count).then(|| Self::OPTIONS[index].0)
    }
}
