//! The bundled example projects load, and their sources come with their material maps.

use std::path::{Path, PathBuf};

use seamsmith_core::project::{Project, resolve_source};
use seamsmith_core::{Channel, Texture};

/// Every `examples/<collection>/<name>/<name>.nova` in the repository.
fn example_projects() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut projects = Vec::new();
    for collection in std::fs::read_dir(&root).expect("examples folder").flatten() {
        for example in std::fs::read_dir(collection.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = example.file_name().to_string_lossy().into_owned();
            let project = example.path().join(format!("{name}.nova"));
            if project.is_file() {
                projects.push(project);
            }
        }
    }

    projects
}

/// Each example parses, and each of its sources loads with a normal and a height map.
#[test]
fn examples_load_with_their_maps() {
    let projects = example_projects();
    assert!(projects.len() >= 10, "found {} examples", projects.len());

    for path in projects {
        let project = Project::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for source in &project.sources {
            let file = resolve_source(&path, source);
            let texture =
                Texture::load(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            for channel in [Channel::Normal, Channel::Height, Channel::Roughness] {
                assert!(
                    texture.maps.contains_key(&channel),
                    "{}: no {} map",
                    file.display(),
                    channel.label()
                );
            }
        }
    }
}
