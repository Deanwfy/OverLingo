//! The webview's own context menu. On a page it only offers to reload it, which an app has
//! no use for, so it is left to where it does something: text being edited or selected.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::Runtime;

/// A plugin because that is how a script reaches every window, however it was made.
pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    let builder = Builder::new("page-menu");
    // Where the inspector is built in, the menu is the way to it and stays whole.
    if cfg!(any(debug_assertions, feature = "devtools")) {
        return builder.build();
    }
    builder.js_init_script(include_str!("page_menu.js")).build()
}
