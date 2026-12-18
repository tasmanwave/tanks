//! Loading of content catalogs from the assets directory.

use std::path::Path;

use crate::arena::{
    ArenaBundle, ContentCatalog, ContentError, StageBundle, load_arena, load_stage,
};

fn read(path: &Path) -> Result<Vec<u8>, ContentError> {
    std::fs::read(path).map_err(|e| ContentError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })
}

fn ron_files(dir: &Path) -> Result<Vec<std::path::PathBuf>, ContentError> {
    let entries = std::fs::read_dir(dir).map_err(|e| ContentError::Io {
        path: dir.display().to_string(),
        message: e.to_string(),
    })?;
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
        .collect();
    paths.sort();
    Ok(paths)
}

pub fn load_stages(dir: &Path) -> Result<Vec<StageBundle>, ContentError> {
    let mut stages = Vec::new();
    for path in ron_files(dir)? {
        stages.push(load_stage(&read(&path)?)?);
    }
    if stages.len() < 5 {
        return Err(ContentError::Io {
            path: dir.display().to_string(),
            message: format!(
                "expected at least 5 campaign stages, found {}",
                stages.len()
            ),
        });
    }
    Ok(stages)
}

pub fn load_arenas(dir: &Path) -> Result<Vec<ArenaBundle>, ContentError> {
    let mut arenas = Vec::new();
    for path in ron_files(dir)? {
        arenas.push(load_arena(&read(&path)?)?);
    }
    if arenas.len() < 2 {
        return Err(ContentError::Io {
            path: dir.display().to_string(),
            message: format!("expected at least 2 PvP arenas, found {}", arenas.len()),
        });
    }
    Ok(arenas)
}

pub fn load_catalog(assets_dir: &Path) -> Result<ContentCatalog, ContentError> {
    Ok(ContentCatalog {
        stages: load_stages(&assets_dir.join("stages"))?,
        arenas: load_arenas(&assets_dir.join("arenas"))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")
    }

    #[test]
    fn shipped_content_is_valid() {
        let catalog = load_catalog(&assets_dir()).expect("shipped content must be valid");
        assert!(catalog.stages.len() >= 5);
        assert!(catalog.arenas.len() >= 2);
        assert!(
            catalog
                .stages
                .iter()
                .all(|stage| stage.content_hash.len() == 64)
        );
    }

    #[test]
    fn shipped_pvp_arenas_have_reachable_grouped_spawns() {
        let catalog = load_catalog(&assets_dir()).expect("shipped content must be valid");
        for arena in &catalog.arenas {
            assert_eq!(arena.grid.pvp_spawns.len(), 4);
            for (index, spawn) in arena.grid.pvp_spawns.iter().enumerate() {
                for other in arena.grid.pvp_spawns.iter().skip(index + 1) {
                    assert!(
                        crate::pathfinding::find_path(
                            &arena.grid,
                            spawn.macro_cell(),
                            other.macro_cell()
                        )
                        .is_some(),
                        "{} spawns are not mutually reachable",
                        arena.def.id
                    );
                }
            }
        }
    }
}
