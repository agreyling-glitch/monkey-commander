//! Native popups keep working when the hidden root viewport gets no frames.
//! Only the window thread owns HMENUs. Workers post a wakeup, never a pointer.
use super::*;
pub(super) const READY: u32 = WM_APP + 0x52;
type Action = Box<dyn FnOnce() + Send>;
pub(crate) enum Item {
    Heading(String),
    Divider,
    Button(String, Action),
    Group(String, Vec<Item>),
}
pub(crate) fn button(label: impl Into<String>, run: impl FnOnce() + Send + 'static) -> Item {
    Item::Button(label.into(), Box::new(run))
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
type ResultMenu = Result<Vec<Item>, String>;
static NEXT: Mutex<Option<(POINT, ResultMenu)>> = Mutex::new(None);

fn label(text: &str) -> Vec<u16> {
    let s: String = text
        .chars()
        .take(128)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    wide(&s.replace('&', "&&"))
}

fn create(items: Vec<Item>, actions: &mut Vec<Option<Action>>) -> HMENU {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return menu;
        }
        for item in items {
            match item {
                Item::Divider => {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                }
                Item::Heading(s) => {
                    AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, label(&s).as_ptr());
                }
                Item::Button(s, action) => {
                    actions.push(Some(action));
                    AppendMenuW(menu, MF_STRING, actions.len(), label(&s).as_ptr());
                }
                Item::Group(s, children) => {
                    let child = create(children, actions);
                    if !child.is_null()
                        && AppendMenuW(menu, MF_POPUP, child as usize, label(&s).as_ptr()) == 0
                    {
                        DestroyMenu(child);
                    }
                }
            }
        }
        menu
    }
}

fn cursor() -> POINT {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
    }
    pt
}

fn show(items: Vec<Item>, pt: POINT, root: bool) {
    if items.is_empty() || ACTIVE.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut actions = Vec::new();
    let menu = create(items, &mut actions);
    let h = hwnd();
    let mut id = 0;
    if !menu.is_null() {
        unsafe {
            if root {
                SetMenuDefaultItem(menu, 1, 0);
            }
            SetForegroundWindow(h);
            id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                h,
                std::ptr::null(),
            );
            PostMessageW(h, WM_NULL, 0, 0);
            DestroyMenu(menu);
        }
    }
    ACTIVE.store(false, Ordering::Release);
    if id > 0
        && let Some(Some(action)) = actions.get_mut(id as usize - 1).map(Option::take)
    {
        action()
    }
}

pub(super) fn root() {
    let mut rows = vec![
        button(
            tr!("Открыть Monkey Commander", "Open Monkey Commander"),
            show_window,
        ),
        Item::Divider,
    ];
    if BUSY.load(Ordering::Acquire) {
        rows.push(Item::Heading("Waiting for Ultimate…".into()));
    } else {
        rows.extend(crate::app::tray_controls::items());
    }
    rows.push(Item::Divider);
    rows.push(button(tr!("Выход", "Exit"), || {
        show_window();
        push(|e| e.quit = true);
    }));
    show(rows, cursor(), true);
    // A reply can arrive inside TrackPopupMenu's nested message loop.
    if !ACTIVE.load(Ordering::Acquire) && NEXT.lock().unwrap().is_some() {
        unsafe {
            PostMessageW(hwnd(), READY, 0, 0);
        }
    }
}

pub(crate) fn confirm(question: &str) -> bool {
    unsafe {
        MessageBoxW(
            hwnd(),
            wide(question).as_ptr(),
            wide("Monkey Commander").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) == IDYES
    }
}

fn error(message: &str) {
    unsafe {
        MessageBoxW(
            hwnd(),
            wide(message).as_ptr(),
            wide("Monkey Commander").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub(crate) fn background(work: impl FnOnce() -> ResultMenu + Send + 'static) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let pt = cursor();
    if let Err(e) = std::thread::Builder::new()
        .name("tray-control".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err("Tray operation stopped.".into()));
            *NEXT.lock().unwrap() = Some((pt, result));
            if unsafe { PostMessageW(hwnd(), READY, 0, 0) } == 0 {
                NEXT.lock().unwrap().take();
                BUSY.store(false, Ordering::Release);
            }
        })
    {
        BUSY.store(false, Ordering::Release);
        error(&e.to_string());
    }
}
pub(super) fn finish() {
    if ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let Some((pt, result)) = NEXT.lock().unwrap().take() else {
        return;
    };
    BUSY.store(false, Ordering::Release);
    match result {
        Ok(rows) => show(rows, pt, false),
        Err(e) => error(&e),
    }
}

#[test]
fn tray_escapes_firmware_mnemonics_and_control_characters() {
    assert_eq!(label("A&B\tC\0D"), wide("A&&B C D"));
}

#[test]
fn tray_native_submenu_dispatches_the_right_command() {
    let mut actions = Vec::new();
    let flag = std::sync::Arc::new(AtomicBool::new(false));
    let fired = flag.clone();
    let menu = create(
        vec![
            button("Open", || panic!("wrong command")),
            Item::Group(
                "Ultimate".into(),
                vec![
                    Item::Heading("Firmware".into()),
                    Item::Divider,
                    button("Select", move || fired.store(true, Ordering::Relaxed)),
                ],
            ),
        ],
        &mut actions,
    );
    assert!(!menu.is_null());
    unsafe {
        let child = GetSubMenu(menu, 1);
        assert!(!child.is_null());
        assert_eq!(GetMenuItemID(child, 2), 2);
        DestroyMenu(menu);
    }
    actions[1].take().unwrap()();
    assert!(flag.load(Ordering::Relaxed));
}
