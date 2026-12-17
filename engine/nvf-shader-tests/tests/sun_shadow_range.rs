//! The outdoor sun's shadow ends by distance from the eye with a fade (vendored
//! bevy_pbr shadows.wesl `fetch_directional_shadow`, `nvf_sun_shadow_fade`), not at the
//! view depth of its last cascade.

mod support;
use support::Compiler;

fn calls(module: &naga::Module, function: &naga::Function, callee: &str) -> bool {
    fn block_calls(module: &naga::Module, block: &naga::Block, callee: &str) -> bool {
        block.iter().any(|statement| match statement {
            naga::Statement::Call { function, .. } => {
                module.functions[*function].name.as_deref().is_some_and(|name| name.ends_with(callee))
            }
            naga::Statement::Block(inner) => block_calls(module, inner, callee),
            naga::Statement::If { accept, reject, .. } => block_calls(module, accept, callee) || block_calls(module, reject, callee),
            _ => false,
        })
    }
    block_calls(module, &function.body, callee)
}

#[test]
fn the_sun_shadow_fades_by_distance_from_the_eye() {
    let mut compiler = Compiler::new(&[]);
    let compiled = compiler.compile("bevy_pbr/render/pbr.wesl", &[]);
    let module = &compiled.module;
    let find = |suffix: &str| {
        module
            .functions
            .iter()
            .find(|(_, function)| function.name.as_deref().is_some_and(|name| name.ends_with(suffix)))
            .map(|(_, function)| function)
            .unwrap_or_else(|| panic!("{suffix} in the production shader"))
    };
    let fetch = find("fetch_directional_shadow");
    assert!(calls(module, fetch, "nvf_sun_shadow_fade"), "fetch_directional_shadow should fade the sun's shadow");
    let fade = find("nvf_sun_shadow_fade");
    assert!(
        fade.expressions.iter().any(|(_, e)| matches!(e, naga::Expression::Math { fun: naga::MathFunction::SmoothStep, .. })),
        "the fade should be a smoothstep"
    );
    // The distance is measured from the eye: the fetch reads the view's world position.
    assert!(
        fetch.expressions.iter().any(|(_, e)| matches!(e, naga::Expression::Math { fun: naga::MathFunction::Length, .. })),
        "the sun's range should be a distance, not a view depth"
    );
}
