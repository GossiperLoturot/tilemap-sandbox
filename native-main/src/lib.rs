use godot::prelude::*;

mod addon;
mod api;
mod panic_hook;
mod types;

struct Extension;

#[gdextension]
unsafe impl ExtensionLibrary for Extension {
    fn on_stage_init(stage: InitStage) {
        if stage == InitStage::Scene {
            let mut engine = godot::classes::Engine::singleton();

            // Register the Context singleton
            engine.register_singleton("Context", &api::Context::new_alloc())
        }
    }

    fn on_stage_deinit(stage: InitStage) {
        if stage == InitStage::Scene {
            let mut engine = godot::classes::Engine::singleton();

            // Unregister the Context singleton
            if let Some(context) = engine.get_singleton("Context") {
                engine.unregister_singleton("Context");
                context.free();
            } else {
                godot_error!("Context singleton not found");
            }
        }
    }
}
