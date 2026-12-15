// Prism material pack: a plain PBR surface (metals, plastics, ceramics, emissives). Lit by Bevy's
// PBR; every parameter is on the .mat.ron, so a variant is one line of `params`.
import bevy_prism::surface::{SurfaceInput, Surface, default_surface};
import prism_generated::pack_pbr::params;

fn surface(in: SurfaceInput) -> Surface {
    var s = default_surface();
    s.base_color = params.base_color.rgb;
    s.metallic = params.metallic;
    s.roughness = params.roughness;
    s.reflectance = params.reflectance;
    s.emissive = params.emissive.rgb * params.emissive_strength;
    return s;
}
