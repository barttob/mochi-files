//! What a screen reader hears of a window: a picture of it in words (`Scene`), given to UI Automation.
//!
//! Windows asks from threads of its own at any time. It is answered from the last scene, so nobody waits for the
//! window; what a reader wants done goes to the window as an `Act`. Nothing is made before the first question.

// Windows' own names, matched on below.
#![allow(non_upper_case_globals)]

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize, SAFEARRAY};
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4, VT_UNKNOWN};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{WM_DESTROY, WM_GETOBJECT, WM_NCDESTROY};
use windows::core::{BOOL, BSTR, Error, HRESULT, IUnknown, IUnknownImpl, Interface, PCWSTR, Result, implement};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Window,
    Group,
    Button,
    /// The heading of a column.
    Heading,
    /// A line in which text is typed.
    Field,
    List,
    Item,
    /// The row of tabs, and one of them.
    Tabs,
    Tab,
    Text,
}

/// One thing in the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    /// The same for the same thing from one scene to the next, and not 0.
    pub id: u64,
    /// The index of what it is in; that comes before it. The first node is the window.
    pub parent: usize,
    pub role: Role,
    pub name: String,
    /// What else there is to know, after the name.
    pub help: String,
    /// Left, top, width and height in pixels from the window's top left; None when it is out of sight.
    pub rect: Option<[f64; 4]>,
    pub disabled: bool,
    /// Whether the keyboard can be there.
    pub focusable: bool,
    /// Whether it is chosen, for what can be.
    pub chosen: Option<bool>,
    /// Which one of how many it is, from 1, when not all are in the scene.
    pub place: Option<(usize, usize)>,
    /// Whether there is something to do with it, as with a click.
    pub acts: bool,
    /// For a field.
    pub text: Option<String>,
    /// For a list that scrolls: how far it is and how much of it is in sight, in percent.
    pub scroll: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub nodes: Vec<Node>,
    /// The id of what has the keyboard, while the window is in front.
    pub focus: Option<u64>,
}

impl Scene {
    fn at(&self, id: u64) -> Option<(usize, &Node)> {
        self.nodes.iter().enumerate().find(|(_, node)| node.id == id)
    }

    fn children(&self, parent: usize) -> impl DoubleEndedIterator<Item = &Node> {
        self.nodes.iter().skip(1).filter(move |node| node.parent == parent)
    }
}

/// What a reader wants done with a node.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Focus,
    /// As a click does.
    Do,
    /// Choose it alone, too, or no longer.
    Choose,
    Add,
    Remove,
    /// Bring it into sight.
    Show,
    /// Scroll the list by its height, or a tenth of that; down when true.
    Page(bool),
    Step(bool),
    /// Scroll the list to so many percent.
    ScrollTo(f64),
    Type(String),
}

struct Shared {
    window: isize,
    scene: Mutex<Scene>,
    act: Box<dyn Fn(u64, Act) + Send + Sync>,
}

impl Shared {
    fn scene(&self) -> MutexGuard<'_, Scene> {
        // Whoever panicked while holding it had only read.
        self.scene.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn window(&self) -> HWND {
        HWND(self.window as _)
    }
}

/// What has changed for a reader to say.
#[derive(Clone, Debug, PartialEq)]
enum Change {
    Focus(u64),
    /// Chosen alone, too, or no longer.
    Chosen(u64),
    Added(u64),
    Removed(u64),
    /// Too much of what is in this list was chosen or not to name each.
    ManyChosen(u64),
    /// Other things are in it now.
    Inside(u64),
    Text(u64, String),
    Say(String),
}

/// More changes of what is chosen than this are told as one.
const MANY: usize = 20;

fn changes(old: &Scene, new: &Scene) -> Vec<Change> {
    let before: HashMap<u64, &Node> = old.nodes.iter().map(|node| (node.id, node)).collect();
    let mut out = Vec::new();
    for (i, node) in new.nodes.iter().enumerate() {
        let Some(was) = before.get(&node.id) else { continue };
        if node.text != was.text
            && let Some(text) = &node.text
        {
            out.push(Change::Text(node.id, text.clone()));
        }
        let index = old.nodes.iter().position(|old| old.id == node.id).unwrap_or(0);
        if !new.children(i).map(|node| node.id).eq(old.children(index).map(|node| node.id)) {
            out.push(Change::Inside(node.id));
        }
        if !matches!(node.role, Role::List | Role::Tabs) {
            continue;
        }
        let before = &before;
        let turned = |to: bool| {
            let is = move |node: &&Node| node.chosen == Some(to);
            new.children(i)
                .filter(is)
                .filter(move |node| before.get(&node.id).is_some_and(|was| was.chosen == Some(!to)))
        };
        let (added, removed) = (turned(true).count(), turned(false).count());
        if added + removed > MANY {
            out.push(Change::ManyChosen(node.id));
        } else if added == 1 && new.children(i).filter(|node| node.chosen == Some(true)).count() == 1 {
            out.extend(turned(true).map(|node| Change::Chosen(node.id)));
        } else {
            out.extend(turned(true).map(|node| Change::Added(node.id)));
            out.extend(turned(false).map(|node| Change::Removed(node.id)));
        }
    }
    // Last, when all else is known.
    if let Some(focus) = new.focus.filter(|_| new.focus != old.focus) {
        out.push(Change::Focus(focus));
    }
    out
}

/// Gives a window's scenes to readers. Use it on the window's thread.
pub struct Reader {
    shared: Arc<Shared>,
    hook: Rc<Hook>,
    /// To the thread that tells what changed, which may have to wait for the reader.
    tell: Option<Sender<Vec<Change>>>,
}

struct Hook {
    shared: Arc<Shared>,
    asked: Cell<bool>,
    first: Box<dyn Fn()>,
}

const HOOK: usize = 1;

impl Reader {
    /// Answers for the window with this handle. `first` is called on its thread at the first question, for the first
    /// scene; `act` on any thread.
    pub fn start(window: isize, first: impl Fn() + 'static, act: impl Fn(u64, Act) + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared { window, scene: Mutex::default(), act: Box::new(act) });
        let hook = Rc::new(Hook { shared: shared.clone(), asked: Cell::new(false), first: Box::new(first) });
        let data = Rc::into_raw(hook.clone());
        if !unsafe { SetWindowSubclass(shared.window(), Some(hooked), HOOK, data as usize) }.as_bool() {
            // SAFETY: nobody took the reference, so it is given back here.
            drop(unsafe { Rc::from_raw(data) });
        }
        Self { shared, hook, tell: None }
    }

    /// Whether anybody has asked yet. Until then nobody needs a scene.
    pub fn is_asked(&self) -> bool {
        self.hook.asked.get()
    }

    /// The window is like this now. `say` is read out as it is.
    pub fn show(&mut self, scene: Scene, say: Option<String>) {
        let mut told = {
            let mut old = self.shared.scene();
            let told = if *old == scene { Vec::new() } else { changes(&old, &scene) };
            *old = scene;
            told
        };
        told.extend(say.map(Change::Say));
        if told.is_empty() || !unsafe { UiaClientsAreListening() }.as_bool() {
            return;
        }
        let shared = self.shared.clone();
        let tell = self.tell.get_or_insert_with(|| {
            let (tx, rx) = channel();
            // Without the thread a reader still finds everything, but is not told.
            let _ = std::thread::Builder::new().name("files-reader".into()).spawn(move || tell_all(&shared, &rx));
            tx
        });
        let _ = tell.send(told);
    }
}

fn tell_all(shared: &Arc<Shared>, changes: &Receiver<Vec<Change>>) {
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    for change in changes.iter().flatten() {
        // A reader that has gone is no reason to stop.
        let _ = tell(shared, change);
    }
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
}

fn tell(shared: &Arc<Shared>, change: Change) -> Result<()> {
    let element = |id: u64| -> IRawElementProviderSimple { Element { shared: shared.clone(), id }.into() };
    let event = |id: u64, event| unsafe { UiaRaiseAutomationEvent(&element(id), event) };
    match change {
        Change::Focus(id) => event(id, UIA_AutomationFocusChangedEventId),
        Change::Chosen(id) => event(id, UIA_SelectionItem_ElementSelectedEventId),
        Change::Added(id) => event(id, UIA_SelectionItem_ElementAddedToSelectionEventId),
        Change::Removed(id) => event(id, UIA_SelectionItem_ElementRemovedFromSelectionEventId),
        Change::ManyChosen(id) => event(id, UIA_Selection_InvalidatedEventId),
        Change::Inside(id) => {
            let mut runtime = runtime_id(id);
            let (at, len) = (runtime.as_mut_ptr(), runtime.len() as i32);
            // SAFETY: `at` points to `len` numbers, which are only read.
            unsafe { UiaRaiseStructureChangedEvent(&element(id), StructureChangeType_ChildrenInvalidated, at, len) }
        }
        Change::Text(id, text) => {
            let (old, new) = (VARIANT::default(), VARIANT::from(text.as_str()));
            unsafe { UiaRaiseAutomationPropertyChangedEvent(&element(id), UIA_ValueValuePropertyId, &old, &new) }
        }
        Change::Say(text) => {
            let Some(window) = shared.scene().nodes.first().map(|node| node.id) else { return Ok(()) };
            let (kind, now) = (NotificationKind_Other, NotificationProcessing_MostRecent);
            unsafe { UiaRaiseNotificationEvent(&element(window), kind, now, &BSTR::from(text), &BSTR::from("files")) }
        }
    }
}

unsafe extern "system" fn hooked(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let hook = data as *const Hook;
    match message {
        WM_GETOBJECT if lparam.0 as i32 == UiaRootObjectId => {
            // SAFETY: the window holds a reference until WM_NCDESTROY; this one outlives whatever `first` does.
            let hook = unsafe {
                Rc::increment_strong_count(hook);
                Rc::from_raw(hook)
            };
            if !hook.asked.replace(true) {
                (hook.first)();
            }
            let root = hook.shared.scene().nodes.first().map(|node| node.id);
            if let Some(id) = root {
                let root: IRawElementProviderSimple = Element { shared: hook.shared.clone(), id }.into();
                return unsafe { UiaReturnRawElementProvider(window, wparam, lparam, &root) };
            }
            // Asked while the window was busy: the next one finds it ready.
            hook.asked.set(false);
        }
        // Lets Windows forget what it holds of this window.
        WM_DESTROY => _ = unsafe { UiaReturnRawElementProvider(window, WPARAM(0), LPARAM(0), None) },
        WM_NCDESTROY => {
            let _ = unsafe { RemoveWindowSubclass(window, Some(hooked), HOOK) };
            let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
            // SAFETY: the reference `start` gave the window, which hears nothing more.
            drop(unsafe { Rc::from_raw(hook) });
            return result;
        }
        _ => {}
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// A node as UI Automation sees it. It outlives the node: then everything asked of it fails.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IInvokeProvider,
    ISelectionProvider,
    ISelectionItemProvider,
    IScrollItemProvider,
    IScrollProvider,
    IValueProvider
)]
struct Element {
    shared: Arc<Shared>,
    id: u64,
}

fn runtime_id(id: u64) -> [i32; 3] {
    [UiaAppendRuntimeId as i32, (id >> 32) as i32, id as i32]
}

fn gone() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

impl Element {
    fn read<T>(&self, read: impl FnOnce(&Scene, usize, &Node) -> T) -> Result<T> {
        let scene = self.shared.scene();
        let (index, node) = scene.at(self.id).ok_or_else(gone)?;
        Ok(read(&scene, index, node))
    }

    fn other(&self, id: u64) -> Self {
        Self { shared: self.shared.clone(), id }
    }

    /// Hands `act` to the window, if the node is still there and takes such.
    fn act(&self, act: Act) -> Result<()> {
        if self.read(|_, _, node| node.disabled)? {
            return Err(Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTENABLED as i32)));
        }
        (self.shared.act)(self.id, act);
        Ok(())
    }
}

// An empty error stands for no element or value, which is an answer too.

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        let node = self.read(|_, _, node| node.clone())?;
        match pattern {
            UIA_InvokePatternId if node.acts => self.to_interface::<IInvokeProvider>().cast(),
            UIA_SelectionPatternId if matches!(node.role, Role::List | Role::Tabs) => {
                self.to_interface::<ISelectionProvider>().cast()
            }
            UIA_SelectionItemPatternId if node.chosen.is_some() => self.to_interface::<ISelectionItemProvider>().cast(),
            UIA_ScrollItemPatternId if node.role == Role::Item => self.to_interface::<IScrollItemProvider>().cast(),
            UIA_ScrollPatternId if node.scroll.is_some() => self.to_interface::<IScrollProvider>().cast(),
            UIA_ValuePatternId if node.text.is_some() => self.to_interface::<IValueProvider>().cast(),
            _ => Err(Error::empty()),
        }
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.read(|scene, index, node| match property {
            UIA_NamePropertyId => node.name.as_str().into(),
            UIA_HelpTextPropertyId if !node.help.is_empty() => node.help.as_str().into(),
            UIA_ControlTypePropertyId => match node.role {
                Role::Window => UIA_WindowControlTypeId,
                Role::Group => UIA_GroupControlTypeId,
                Role::Button => UIA_ButtonControlTypeId,
                Role::Heading => UIA_HeaderItemControlTypeId,
                Role::Field => UIA_EditControlTypeId,
                Role::List => UIA_ListControlTypeId,
                Role::Item => UIA_ListItemControlTypeId,
                Role::Tabs => UIA_TabControlTypeId,
                Role::Tab => UIA_TabItemControlTypeId,
                Role::Text => UIA_TextControlTypeId,
            }
            .0
            .into(),
            UIA_IsEnabledPropertyId => (!node.disabled).into(),
            UIA_IsKeyboardFocusablePropertyId => node.focusable.into(),
            UIA_HasKeyboardFocusPropertyId => (scene.focus == Some(node.id)).into(),
            UIA_IsOffscreenPropertyId => (index > 0 && node.rect.is_none()).into(),
            UIA_PositionInSetPropertyId if node.place.is_some() => node.place.map_or(0, |(at, _)| at as i32).into(),
            UIA_SizeOfSetPropertyId if node.place.is_some() => node.place.map_or(0, |(_, of)| of as i32).into(),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        if self.read(|_, index, _| index)? > 0 {
            return Err(Error::empty());
        }
        unsafe { UiaHostProviderFromHwnd(self.shared.window()) }
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let to = self.read(|scene, index, node| {
            let mut beside = scene.children(node.parent).map(|node| node.id);
            match direction {
                // What is around the window is Windows' business.
                NavigateDirection_FirstChild => scene.children(index).next().map(|node| node.id),
                NavigateDirection_LastChild => scene.children(index).next_back().map(|node| node.id),
                _ if index == 0 => None,
                NavigateDirection_Parent => scene.nodes.get(node.parent).map(|node| node.id),
                NavigateDirection_NextSibling => beside.skip_while(|&id| id != node.id).nth(1),
                NavigateDirection_PreviousSibling => {
                    let at = beside.position(|id| id == node.id)?;
                    scene.children(node.parent).nth(at.checked_sub(1)?).map(|node| node.id)
                }
                _ => None,
            }
        })?;
        to.map(|id| self.other(id).into()).ok_or_else(Error::empty)
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // The window has one of Windows' own.
        if self.read(|_, index, _| index)? == 0 {
            return Ok(std::ptr::null_mut());
        }
        let id = runtime_id(self.id);
        // SAFETY: a vector of as many numbers as are put into it; the caller frees it.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, id.len() as u32);
            for (i, number) in (0i32..).zip(&id) {
                SafeArrayPutElement(array, &i, std::ptr::from_ref(number).cast())?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let Some([left, top, width, height]) = self.read(|_, _, node| node.rect)? else {
            return Ok(UiaRect::default());
        };
        let mut corner = POINT::default();
        unsafe { ClientToScreen(self.shared.window(), &mut corner) }.ok()?;
        Ok(UiaRect { left: left + f64::from(corner.x), top: top + f64::from(corner.y), width, height })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        self.act(Act::Focus)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        let root = self.shared.scene().nodes.first().map(|node| node.id).ok_or_else(gone)?;
        Ok(self.other(root).into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Element_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut point = POINT { x: x as i32, y: y as i32 };
        unsafe { ScreenToClient(self.shared.window(), &mut point) }.ok()?;
        let (x, y) = (f64::from(point.x), f64::from(point.y));
        let over = |[left, top, width, height]: [f64; 4]| {
            (left..left + width).contains(&x) && (top..top + height).contains(&y)
        };
        // What is in something comes after it, and what lies over something else too.
        let scene = self.shared.scene();
        let found = scene.nodes.iter().rev().find(|node| node.rect.is_some_and(over)).map(|node| node.id);
        found.map(|id| self.other(id).into()).ok_or_else(Error::empty)
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let focus = self.shared.scene().focus;
        focus.map(|id| self.other(id).into()).ok_or_else(Error::empty)
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.act(Act::Do)
    }
}

impl ISelectionProvider_Impl for Element_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let chosen: Vec<u64> = self.read(|scene, index, _| {
            scene.children(index).filter(|node| node.chosen == Some(true)).map(|node| node.id).collect()
        })?;
        // SAFETY: a vector of as many elements as are put into it, each of which it holds itself; the caller frees it.
        unsafe {
            let array = SafeArrayCreateVector(VT_UNKNOWN, 0, chosen.len() as u32);
            for (i, id) in (0i32..).zip(chosen) {
                let element: IRawElementProviderSimple = self.other(id).into();
                SafeArrayPutElement(array, &i, element.as_raw())?;
            }
            Ok(array)
        }
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        self.read(|_, _, node| (node.role == Role::List).into())
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        self.act(Act::Choose)
    }

    fn AddToSelection(&self) -> Result<()> {
        self.act(Act::Add)
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.act(Act::Remove)
    }

    fn IsSelected(&self) -> Result<BOOL> {
        self.read(|_, _, node| (node.chosen == Some(true)).into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        let list = self.read(|scene, _, node| scene.nodes.get(node.parent).map(|node| node.id))?;
        list.map(|id| self.other(id).into()).ok_or_else(gone)
    }
}

impl IScrollItemProvider_Impl for Element_Impl {
    fn ScrollIntoView(&self) -> Result<()> {
        self.act(Act::Show)
    }
}

impl IScrollProvider_Impl for Element_Impl {
    fn Scroll(&self, _: ScrollAmount, down: ScrollAmount) -> Result<()> {
        match down {
            ScrollAmount_LargeDecrement => self.act(Act::Page(false)),
            ScrollAmount_LargeIncrement => self.act(Act::Page(true)),
            ScrollAmount_SmallDecrement => self.act(Act::Step(false)),
            ScrollAmount_SmallIncrement => self.act(Act::Step(true)),
            _ => Ok(()),
        }
    }

    fn SetScrollPercent(&self, _: f64, down: f64) -> Result<()> {
        // Below 0 means leaving it as it is.
        if (0.0..=100.0).contains(&down) { self.act(Act::ScrollTo(down)) } else { Ok(()) }
    }

    fn HorizontalScrollPercent(&self) -> Result<f64> {
        Ok(UIA_ScrollPatternNoScroll)
    }

    fn VerticalScrollPercent(&self) -> Result<f64> {
        self.read(|_, _, node| node.scroll.map_or(UIA_ScrollPatternNoScroll, |(at, _)| at))
    }

    fn HorizontalViewSize(&self) -> Result<f64> {
        Ok(100.0)
    }

    fn VerticalViewSize(&self) -> Result<f64> {
        self.read(|_, _, node| node.scroll.map_or(100.0, |(_, seen)| seen))
    }

    fn HorizontallyScrollable(&self) -> Result<BOOL> {
        Ok(false.into())
    }

    fn VerticallyScrollable(&self) -> Result<BOOL> {
        self.read(|_, _, node| node.scroll.is_some().into())
    }
}

impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, text: &PCWSTR) -> Result<()> {
        // SAFETY: UI Automation passes a text ending in 0.
        self.act(Act::Type(unsafe { text.to_string() }?))
    }

    fn Value(&self) -> Result<BSTR> {
        self.read(|_, _, node| BSTR::from(node.text.as_deref().unwrap_or_default()))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    fn node(id: u64, parent: usize, role: Role, name: &str) -> Node {
        Node { id, parent, role, name: name.into(), rect: Some([id as f64, 10.0, 5.0, 5.0]), ..Node::default() }
    }

    fn scene() -> Scene {
        let item = |id, name: &str, chosen| Node {
            chosen: Some(chosen),
            acts: true,
            place: Some((id as usize - 2, 50)),
            ..node(id, 1, Role::Item, name)
        };
        let nodes = vec![
            node(1, 0, Role::Window, "Files"),
            Node { scroll: Some((25.0, 50.0)), ..node(2, 0, Role::List, "Kyoto") },
            item(3, "a", false),
            item(4, "b", true),
            Node { text: Some("C:\\".into()), ..node(9, 0, Role::Field, "Path") },
        ];
        Scene { nodes, focus: Some(4) }
    }

    #[test]
    fn a_reader_is_told_what_changed_and_the_keyboard_last() {
        let old = scene();
        assert_eq!(changes(&old, &old), []);
        let mut new = scene();
        new.nodes[2].chosen = Some(true);
        new.nodes[3].chosen = Some(false);
        new.nodes[4].text = Some("D:\\".into());
        new.focus = Some(3);
        let text = Change::Text(9, "D:\\".into());
        assert_eq!(changes(&old, &new), [Change::Chosen(3), text, Change::Focus(3)]);
        new = scene();
        new.nodes[2].chosen = Some(true);
        assert_eq!(changes(&old, &new), [Change::Added(3)]);
        new.nodes.remove(3);
        new.focus = None;
        assert_eq!(changes(&old, &new), [Change::Inside(2), Change::Chosen(3)], "nobody hears of a window behind");
        let many = |chosen| {
            let mut scene = scene();
            scene.nodes.truncate(2);
            scene.nodes.extend((100..200).map(|id| Node { chosen: Some(chosen), ..node(id, 1, Role::Item, "x") }));
            scene
        };
        assert_eq!(changes(&many(false), &many(true)), [Change::ManyChosen(2)]);
    }

    /// The question a real reader asks, from another thread, of a real window.
    #[test]
    fn windows_finds_everything_and_acts_arrive() {
        let (tx, rx) = sync_channel(1);
        let (acts_tx, acts) = channel();
        let acts_tx = Mutex::new(acts_tx);
        let thread = std::thread::spawn(move || {
            let style = WS_OVERLAPPEDWINDOW;
            let window = unsafe {
                CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    w!("x"),
                    style,
                    50,
                    60,
                    300,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .unwrap();
            let reader: Rc<std::cell::RefCell<Option<Reader>>> = Rc::default();
            let later = reader.clone();
            let first = move || later.borrow_mut().as_mut().unwrap().show(scene(), None);
            let act = move |id, act| acts_tx.lock().unwrap().send((id, act)).unwrap();
            *reader.borrow_mut() = Some(Reader::start(window.0 as isize, first, act));
            tx.send(window.0 as isize).unwrap();
            let mut message = MSG::default();
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
                unsafe { DispatchMessageW(&message) };
                if !unsafe { IsWindow(Some(window)) }.as_bool() {
                    break;
                }
            }
        });
        let window = HWND(rx.recv().unwrap() as _);
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
            let client: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let root = client.ElementFromHandle(window).unwrap();
            let name = |id: &str| {
                let is = client.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(id)).unwrap();
                root.FindFirst(TreeScope_Descendants, &is).unwrap()
            };
            let (list, b) = (name("Kyoto"), name("b"));
            assert_eq!(list.CurrentControlType().unwrap(), UIA_ListControlTypeId);
            let all = list.FindAll(TreeScope_Children, &client.CreateTrueCondition().unwrap()).unwrap();
            assert_eq!(all.Length().unwrap(), 2);
            assert_eq!(all.GetElement(1).unwrap().CurrentName().unwrap(), "b");
            let mut corner = POINT::default();
            assert!(ClientToScreen(window, &mut corner).as_bool());
            let rect = b.CurrentBoundingRectangle().unwrap();
            assert_eq!((rect.left - corner.x, rect.top - corner.y, rect.right - rect.left), (4, 10, 5));
            let number = |property| i32::try_from(&b.GetCurrentPropertyValue(property).unwrap()).unwrap();
            assert_eq!((number(UIA_PositionInSetPropertyId), number(UIA_SizeOfSetPropertyId)), (2, 50));

            let chosen: IUIAutomationSelectionPattern = list.GetCurrentPatternAs(UIA_SelectionPatternId).unwrap();
            let chosen = chosen.GetCurrentSelection().unwrap();
            assert_eq!(chosen.Length().unwrap(), 1);
            assert_eq!(chosen.GetElement(0).unwrap().CurrentName().unwrap(), "b");
            let scroll: IUIAutomationScrollPattern = list.GetCurrentPatternAs(UIA_ScrollPatternId).unwrap();
            assert_eq!(scroll.CurrentVerticalScrollPercent().unwrap(), 25.0);
            let value: IUIAutomationValuePattern = name("Path").GetCurrentPatternAs(UIA_ValuePatternId).unwrap();
            assert_eq!(value.CurrentValue().unwrap(), "C:\\");

            value.SetValue(&BSTR::from("D:\\")).unwrap();
            let a: IUIAutomationInvokePattern = name("a").GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            a.Invoke().unwrap();
            // Windows moves the keyboard there first.
            let next = || loop {
                match acts.recv_timeout(Duration::from_secs(5)).unwrap() {
                    (_, Act::Focus) => {}
                    act => break act,
                }
            };
            assert_eq!(next(), (9, Act::Type("D:\\".into())));
            assert_eq!(next(), (3, Act::Do));
            PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        }
        thread.join().unwrap();
    }
}
