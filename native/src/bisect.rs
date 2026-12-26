use std::cell::RefCell;
use std::rc::Rc;

use pzmm_app::BisectView;
use pzmm_core::bisect::{Answer, Mode, Outcome};
use slint::ComponentHandle;

use crate::names::bare;
use crate::order::list;
use crate::profile::{self, Did};
use crate::state::{State, attempt, job, open_outside, state};
use crate::{Hunt, Profile, Tab, console, home, notices, shell};

const ANSWERS: [(Answer, &str); 3] = [
    (Answer::Failed, "failed"),
    (Answer::Passed, "passed"),
    (Answer::Skip, "skip"),
];

thread_local! {
    static SEARCH: RefCell<Option<BisectView>> = const { RefCell::new(None) };
    static PLAYED: RefCell<Option<u32>> = const { RefCell::new(None) };
}

pub fn open() -> bool {
    SEARCH.with_borrow(Option::is_some)
}

pub fn profiles() -> Option<(String, String)> {
    SEARCH.with_borrow(|b| b.as_ref().map(|b| (b.profile.clone(), b.origin.clone())))
}

pub fn load(_: &Rc<State>) {
    job(
        |x| x.bisect_open().ok().flatten(),
        |s, b| {
            SEARCH.set(b);
            show(s);
            home::show(s);
        },
    );
}

pub fn played(profile: &str) {
    let round =
        SEARCH.with_borrow(|b| b.as_ref().filter(|b| b.profile == profile).map(|b| b.round));
    if round.is_some() {
        PLAYED.set(round);
    }
}

fn name_of(s: &State, id: &str) -> String {
    s.view()
        .and_then(|v| {
            v.rows
                .iter()
                .find(|r| bare(&r.id) == bare(id))
                .map(|r| r.name.clone())
        })
        .unwrap_or_else(|| id.into())
}

fn origin_name(s: &State, origin: &str) -> String {
    s.profiles
        .borrow()
        .iter()
        .find(|p| p.id == origin)
        .map_or_else(|| origin.into(), |p| p.name.clone())
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Hunt>();
    SEARCH.with_borrow(|b| {
        let o = s.open.borrow();
        let showing = o
            .session
            .as_ref()
            .filter(|x| !x.finished)
            .map(|x| x.profile.clone())
            .or_else(|| o.id.clone());
        let Some(b) = b.as_ref().filter(|b| Some(&b.profile) == showing.as_ref()) else {
            return ui.set_shown(false);
        };
        let playing = o.starting || o.playing();
        let can = PLAYED.with_borrow(|p| *p == Some(b.round))
            && !playing
            && o.session
                .as_ref()
                .is_some_and(|x| x.finished && x.profile == b.profile);
        drop(o);
        let names = |ids: &[String]| {
            ids.iter()
                .map(|id| name_of(s, id))
                .collect::<Vec<_>>()
                .join(", ")
        };
        ui.set_playing(playing);
        ui.set_can_answer(can);
        ui.set_undoes(b.round > 1);
        ui.set_meta(
            format!(
                "{} · {}",
                s.fill(
                    "bisect.round",
                    &[
                        ("n", &b.round.to_string()),
                        ("m", &b.rounds_left.to_string())
                    ]
                ),
                s.count("bisect.left", b.suspects)
            )
            .into(),
        );
        let (kind, verdict) = match &b.outcome {
            None => (0, String::new()),
            Some(Outcome::Culprit(id)) => (1, s.fill("bisect.culprit", &[("m", &name_of(s, id))])),
            Some(Outcome::Group(ids)) => (1, s.fill("bisect.group", &[("m", &names(ids))])),
            Some(Outcome::Together(ids)) => (1, s.fill("bisect.together", &[("m", &names(ids))])),
            Some(Outcome::NotReproduced) => (2, s.t("bisect.not_reproduced")),
            Some(Outcome::NotTheMods) => (3, s.t("bisect.not_mods")),
        };
        ui.set_outcome(kind);
        ui.set_verdict(verdict.into());
        let culprit = if let Some(Outcome::Culprit(id)) = &b.outcome {
            Some(id)
        } else {
            None
        };
        ui.set_disable_text(
            culprit
                .map(|_| s.fill("bisect.disable_in", &[("p", &origin_name(s, &b.origin))]))
                .unwrap_or_default()
                .into(),
        );
        let workshop = culprit.and_then(|id| {
            s.view()?
                .rows
                .iter()
                .find(|r| bare(&r.id) == bare(id))?
                .workshop_id
        });
        ui.set_workshop(workshop.map(|id| id.to_string()).unwrap_or_default().into());
        let said = if b.testing.is_empty() {
            s.count("bisect.control", b.suspects)
        } else {
            s.count("bisect.testing", b.testing.len())
        };
        let more = if b.testing.len() > 6 { "…" } else { "" };
        let who = if b.testing.is_empty() {
            String::new()
        } else {
            format!("{}{more}", names(&b.testing[..b.testing.len().min(6)]))
        };
        ui.set_testing(notices::flow(&[(&said, 0), (&who, notices::DIM)]));
        ui.set_mode(
            match (b.mode, b.flaky) {
                (Mode::Together, _) => s.t("bisect.mode_together"),
                (_, true) => s.t("bisect.mode_flaky"),
                _ => String::new(),
            }
            .into(),
        );
        let suggested = b
            .suggestion
            .and_then(|a| ANSWERS.iter().position(|(x, _)| *x == a))
            .filter(|_| can);
        ui.set_suggested(suggested.map_or(-1, |i| i as i32));
        ui.set_suggestion(
            suggested
                .map(|i| s.t(&format!("bisect.suggestion.{}", ANSWERS[i].1)))
                .unwrap_or_default()
                .into(),
        );
        ui.set_answers(list(
            ANSWERS
                .iter()
                .map(|(_, k)| s.t(&format!("bisect.answer.{k}")).into())
                .collect(),
        ));
        ui.set_shown(true);
    });
}

fn receive(s: &Rc<State>, b: BisectView) {
    SEARCH.set(Some(b));
    profile::load(s);
    console::show(s);
    show(s);
}

pub fn start(s: &Rc<State>, origin: String, flaky: bool) {
    let name = s.fill("bisect.profile_name", &[("p", &origin_name(s, &origin))]);
    attempt(
        move |x| x.bisect_start(origin, name, flaky),
        |s, b| {
            let id = b.profile.clone();
            SEARCH.set(Some(b));
            shell::load_profiles(s, Some(id));
            s.ui.global::<Profile>().set_tab(Tab::Console);
        },
    );
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Hunt>();
    macro_rules! on {
        ($name:ident, |$s:ident, $b:ident $(, $a:ident)*| $body:expr) => {
            ui.$name(move |$($a),*| {
                let search = SEARCH.with_borrow(|b| b.as_ref().map(|b| (b.profile.clone(), b.origin.clone(), b.round, b.outcome.clone())));
                if let (Some($s), Some($b)) = (state(), search) { $body; }
            })
        };
    }
    on!(on_play, |s, b| {
        profile::select(&s, &b.0);
        played(&b.0);
        profile::play(&s);
    });
    on!(on_answer, |_s, b, i| {
        let answer = ANSWERS[i as usize].0;
        attempt(move |x| x.bisect_answer(b.0, answer, b.2), receive);
    });
    on!(on_undo, |_s, b| attempt(
        move |x| x.bisect_undo(b.0, b.2),
        receive
    ));
    on!(on_end, |_s, b| attempt(
        move |x| x.bisect_cancel(b.0),
        move |s, ()| {
            SEARCH.set(None);
            shell::load_profiles(s, Some(b.1));
        }
    ));
    on!(on_disable, |s, b| if let Some(Outcome::Culprit(id)) = b.3 {
        let said = s.fill(
            "bisect.disabled",
            &[("m", &name_of(&s, &id)), ("p", &origin_name(&s, &b.1))],
        );
        profile::run(
            &s,
            Some(said),
            move |x, _| x.set_enabled(b.1, id, false).map(|_| Did::default()),
            |_, _| (),
        );
    });
    ui.on_open_workshop(|id| {
        if let (Some(s), Err(e)) = (
            state(),
            open_outside(&pzmm_core::zb::steam_workshop_url(id.parse().unwrap_or(0))),
        ) {
            s.fail(&e);
        }
    });
}
