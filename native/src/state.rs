use std::cell::{Cell, RefCell};
use std::rc::Rc;

use pzmm_app::{Environment, Preferences, ProfileSummary, R, logging};
use pzmm_core::app_settings::AppSettings;
use slint::{ComponentHandle, SharedString};

use crate::profile::{Open, Undo};
use crate::source::Source;
use crate::{App as Window, Notice, Shell, Tr, texts, theme};

pub type Action = Box<dyn FnOnce(&Rc<State>)>;

pub struct State {
    pub ui: Window,
    pub source: Source,
    prefs: RefCell<Preferences>,
    pub settings: RefCell<Option<AppSettings>>,
    pub environment: RefCell<Option<Environment>>,
    pub profiles: RefCell<Vec<ProfileSummary>>,
    pub open: RefCell<Open>,
    pub undo: RefCell<Option<Undo>>,
    pub action: RefCell<Option<Action>>,
    pub loaded: Cell<bool>,
}

thread_local!(static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) });

pub fn state() -> Option<Rc<State>> {
    STATE.with(|s| s.borrow().clone())
}

pub fn job<T: Send + 'static>(
    work: impl FnOnce(&Source) -> T + Send + 'static,
    then: impl FnOnce(&Rc<State>, T) + Send + 'static,
) {
    let Some(source) = state().map(|s| s.source.clone()) else {
        return;
    };
    std::thread::spawn(move || {
        let result = work(&source);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(s) = state() {
                then(&s, result);
            }
        });
    });
}

pub fn attempt<T: Send + 'static>(
    work: impl FnOnce(&Source) -> R<T> + Send + 'static,
    then: impl FnOnce(&Rc<State>, T) + Send + 'static,
) {
    job(work, |s, r| match r {
        Ok(v) => then(s, v),
        Err(e) => s.fail(&e),
    });
}

impl State {
    pub fn start(ui: Window, source: Source, prefs: Preferences) -> Rc<State> {
        let s = Rc::new(State {
            ui,
            source,
            prefs: RefCell::new(prefs),
            settings: RefCell::default(),
            environment: RefCell::default(),
            profiles: RefCell::default(),
            open: RefCell::default(),
            undo: RefCell::default(),
            action: RefCell::default(),
            loaded: Cell::new(false),
        });
        STATE.with(|x| *x.borrow_mut() = Some(s.clone()));
        s
    }

    pub fn stop() {
        STATE.with(|x| *x.borrow_mut() = None);
    }

    pub fn pref(&self, key: &str) -> Option<String> {
        self.prefs.borrow().get(key).cloned()
    }

    pub fn remember(&self, key: &str, value: Option<&str>) {
        let mut p = self.prefs.borrow_mut();
        let old = match value {
            Some(v) => p.insert(key.into(), v.into()),
            None => p.remove(key),
        };
        if old.as_deref() != value
            && let Err(e) = self.source.remember(p.clone())
        {
            logging::error(&format!("preferences: {e}"));
        }
    }

    pub fn language(&self) -> String {
        self.ui.global::<Tr>().get_language().into()
    }

    pub fn t(&self, key: &str) -> String {
        texts::text(key, &self.language())
    }

    pub fn fill(&self, key: &str, values: &[(&str, &str)]) -> String {
        texts::fill(key, &self.language(), values)
    }

    pub fn count(&self, key: &str, n: usize) -> String {
        self.fill(key, &[("n", &n.to_string())])
    }

    pub fn notify(&self, text: impl Into<SharedString>) {
        self.tell(text, false, None, None);
    }

    pub fn tell(
        &self,
        text: impl Into<SharedString>,
        error: bool,
        undo: Option<Undo>,
        action: Option<(String, Action)>,
    ) {
        let (name, action) = action.map_or_else(Default::default, |(n, a)| (n, Some(a)));
        self.ui.global::<Shell>().set_notice(Notice {
            text: text.into(),
            error,
            undo: undo.is_some(),
            action: name.into(),
        });
        *self.undo.borrow_mut() = undo;
        *self.action.borrow_mut() = action;
    }

    pub fn tell_undo(
        &self,
        text: impl Into<SharedString>,
        undo: impl FnOnce(&Rc<State>) + 'static,
    ) {
        self.tell(text, false, None, Some((String::new(), Box::new(undo))));
        let shell = self.ui.global::<Shell>();
        shell.set_notice(Notice {
            undo: true,
            ..shell.get_notice()
        });
    }

    pub fn fail(&self, error: &str) {
        self.tell(texts::error(error, &self.language()), true, None, None);
    }

    pub fn fail_with(&self, key: &str, error: &str) {
        self.tell(
            self.fill(key, &[("e", &texts::error_inside(error, &self.language()))]),
            true,
            None,
            None,
        );
    }

    pub fn is_demo(&self) -> bool {
        self.source.is_demo()
    }

    pub fn clear_notice(&self) {
        self.ui.global::<Shell>().set_notice(Notice::default());
    }

    pub fn paint(&self) {
        let dark = match self.pref("tema").as_deref() {
            Some("claro") => false,
            Some("oscuro") => true,
            _ => self.ui.get_system_dark(),
        };
        theme::apply(&self.ui, theme::PALETTES[self.palette()], dark);
    }

    pub fn palette(&self) -> usize {
        let p = self.pref("palette");
        theme::PALETTES
            .iter()
            .position(|x| Some(*x) == p.as_deref())
            .unwrap_or(0)
    }
}

fn is_address(target: &str) -> bool {
    let item = target.strip_prefix("steam://url/CommunityFilePage/");
    target.starts_with("https://")
        || target.starts_with("http://")
        || item.is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

pub fn open_outside(target: &str) -> R<()> {
    #[cfg(feature = "demo")]
    if crate::demo::asked() {
        return Ok(());
    }
    if is_address(target) {
        return pzmm_core::platform::open_address(target);
    }
    let path = std::path::Path::new(target);
    if !path.is_absolute() {
        return Err("solo se abren enlaces web (http o https)".into());
    }
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new("explorer");
        command.raw_arg(format!("/select,\"{}\"", target.replace('/', "\\")));
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(path.parent().filter(|_| path.is_file()).unwrap_or(path));
        command
    };
    command.spawn().map(|_| ()).map_err(|e| e.to_string())
}
