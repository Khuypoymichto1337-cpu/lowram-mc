//! Content-addressed store, upstream metadata clients, and instance builder for `lowram-mc`.

pub mod api;
pub mod builder;
pub mod exporter;
pub mod modrinth;
pub mod store;

pub use api::{
    CurlHttpClient, FabricMeta, HttpClient, JreAsset, McVersionMeta, fetch_adoptium_jre,
    fetch_fabric_meta, fetch_mojang_version,
};
pub use builder::{BuiltInstance, STARTER_SCARPET_AFK, build_instance, list_instances};
pub use exporter::{ExportedBundle, export_windows_bundle};
pub use modrinth::{
    ResolvedMod, format_modlock_toml, install_resolved_mods, resolve_mod_list, resolve_modrinth_mod,
};
pub use store::ContentStore;
