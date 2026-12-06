pub mod clawd;

pub fn all_assets() -> impl Iterator<Item = &'static super::asset::MascotAsset> {
    clawd::LADDER
        .iter()
        .flat_map(|(idle, dance, think)| [*idle, *dance, *think])
}
