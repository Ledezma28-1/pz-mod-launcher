use crate::{App as Window, Clip};
use slint::ComponentHandle;

pub fn copy(ui: &Window, text: &str) {
    #[cfg(feature = "demo")]
    if crate::demo::asked() {
        return;
    }
    ui.global::<Clip>().set_text(text.into());
    ui.invoke_copy_clip();
}
