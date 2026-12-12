//! Without the Studio's environment the plugin adds nothing.

use bevy::prelude::*;
use prism_studio_link::{StudioLink, log_layer};

#[test]
fn a_game_that_the_studio_did_not_launch_pays_nothing() {
    // SAFETY: the only test of this binary.
    unsafe {
        std::env::remove_var(prism_slp::ENV_PORT);
        std::env::remove_var(prism_slp::ENV_TOKEN);
        std::env::remove_var(prism_slp::ENV_DUMP_SCHEMA);
    }
    let mut app = App::new();
    app.add_plugins(StudioLink::default());
    assert!(!app.is_plugin_added::<bevy::remote::RemotePlugin>());
    assert!(!prism_slp::hub().enabled());
    assert!(log_layer(&mut app).is_none());
    app.update();
}
