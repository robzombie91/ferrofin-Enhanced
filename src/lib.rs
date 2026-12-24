mod branding;
mod compat;
mod portable;
mod profile;
mod resources;
mod services;
mod styles;

#[cfg(target_arch = "wasm32")]
include!("component.rs");

#[cfg(test)]
mod route_tests;
