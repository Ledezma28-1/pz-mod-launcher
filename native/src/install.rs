use std::rc::Rc;

use slint::ComponentHandle;

use crate::order::list;
use crate::state::{State, attempt, job, state};
use crate::{BackupRow, Install, shell, texts, when};

fn enter(s: &Rc<State>) {
    show(s);
    job(
        |x| x.backups(),
        |s, r| {
            let ui = s.ui.global::<Install>();
            let l = s.language();
            let all = r.unwrap_or_else(|e| {
                s.fail(&e);
                Vec::new()
            });
            ui.set_backups(list(
                all.iter()
                    .map(|b| BackupRow {
                        name: b.name.as_str().into(),
                        when: when::stamp(b.created as i64, &l).into(),
                        reason: texts::error(&b.reason, &l).into(),
                        files: s.count("install.files", b.files).into(),
                    })
                    .collect(),
            ));
            ui.set_read(true);
        },
    );
}

pub fn show(s: &State) {
    let ui = s.ui.global::<Install>();
    let e = s.environment.borrow();
    let Some(e) = &*e else { return };
    let g = &e.game;
    ui.set_version(g.version_text.as_str().into());
    let build = g.build.as_ref().map(|b| {
        format!(
            " · build {b}{}",
            g.branch
                .as_ref()
                .map(|r| format!(" · {r}"))
                .unwrap_or_default()
        )
    });
    ui.set_build(build.unwrap_or_default().into());
    ui.set_folder(g.folder.as_str().into());
    ui.set_java(g.java.as_deref().unwrap_or_default().into());
    let l = s.language();
    ui.set_changes(list(
        e.modifications
            .iter()
            .map(|m| texts::error(m, &l).into())
            .collect(),
    ));
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Install>();
    ui.on_entered(|| {
        if let Some(s) = state() {
            enter(&s);
        }
    });
    ui.on_restore(|name| {
        let name = name.to_string();
        attempt(
            move |x| x.backup_restore(name),
            |s, n| {
                s.notify(s.count("install.restored", n));
                shell::load_environment(s);
            },
        );
    });
}
