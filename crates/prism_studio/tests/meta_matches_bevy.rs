//! The `.meta` the Studio writes is what Bevy's own loader settings read (S3). The Studio never
//! adds keys of its own to a `.meta` (proposal §1.3.4), so the template and the sampler presets in
//! `prism_studio_core::import` are checked here against the real `ImageLoaderSettings` and
//! `ImageSampler` of the Bevy this project builds with: if Bevy changes the shape, this fails.

use bevy::image::{ImageLoaderSettings, ImageSampler};
use prism_studio_core::import::{SAMPLER_LINEAR, SAMPLER_NEAREST, TEXTURE_META};
use serde::Deserialize;

#[derive(Deserialize)]
struct Meta {
    meta_format_version: String,
    asset: Action,
}

#[derive(Deserialize)]
enum Action {
    Load {
        loader: String,
        settings: ImageLoaderSettings,
    },
}

#[test]
fn the_template_reads_as_bevys_image_loader_settings() {
    let meta: Meta = ron::from_str(TEXTURE_META).expect("Bevy's loader settings read the template");
    assert_eq!(meta.meta_format_version, "1.0");
    let Action::Load { loader, settings } = meta.asset;
    assert_eq!(loader, "bevy_image::image_loader::ImageLoader");
    assert!(settings.is_srgb);
    assert!(matches!(settings.sampler, ImageSampler::Default));
    // and writing Bevy's defaults gives the same settings (the template is the default)
    let default = ImageLoaderSettings::default();
    assert_eq!(default.is_srgb, settings.is_srgb);
}

#[test]
fn the_sampler_presets_are_bevys_nearest_and_linear() {
    let nearest: ImageSampler = ron::from_str(SAMPLER_NEAREST).expect("nearest reads");
    let linear: ImageSampler = ron::from_str(SAMPLER_LINEAR).expect("linear reads");
    assert_eq!(
        ron::to_string(&nearest).unwrap(),
        ron::to_string(&ImageSampler::nearest()).unwrap()
    );
    assert_eq!(
        ron::to_string(&linear).unwrap(),
        ron::to_string(&ImageSampler::linear()).unwrap()
    );
}
