//! Saved workflows: the programs of a workspace with their folders, its
//! layout and where each window stood, kept under a name and opened again
//! (`gevrek workflow`). Each is a file of its own in `workflows` beside the
//! configuration, to be read and changed by hand as well.

use crate::geometry::Rect;
use crate::layout::LayoutType;
use crate::settings::LaunchProfile;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Workflow {
    /// What it is called, and its workspace after it.
    #[serde(default)]
    pub name: String,
    /// The layout of the workspace; without one, that of any new workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutType>,
    /// Its windows, in the order of the layout.
    #[serde(default)]
    pub windows: Vec<WorkflowWindow>,
    #[serde(flatten)]
    pub extra: crate::Extra,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct WorkflowWindow {
    /// What its program calls itself (the application id): a window of a
    /// program that another one started is known by it.
    pub app: String,
    /// How the program is started.
    pub launch: LaunchProfile,
    /// The session of the terminal beacon it showed: it is opened on that
    /// one again (the program is beacon then, and `launch` says where it
    /// is).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// It floats.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub floating: bool,
    /// Where it is: of a floating window, counted from the corner of the
    /// room its display has for windows; of a tiled one under the layout
    /// Space, on the canvas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Rect>,
    /// Windows with the same number here share one place, as tabs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    /// Of those, the one that is seen.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_front: bool,
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl WorkflowWindow {
    /// How it is started, with its session.
    pub fn started(&self) -> LaunchProfile {
        let mut launch = self.launch.clone();
        if let Some(session) = &self.session {
            // (A window for one pane alone has no bars, and keeps none.)
            let bare = ["--pane", "--focus-mode"];
            let bare = launch.args.iter().any(|one| bare.contains(&one.as_str()));
            launch.args = vec!["--session".to_string(), session.clone()];
            launch.args.extend(bare.then(|| "--focus-mode".to_string()));
        }
        launch
    }
}

/// The folder they are kept in, of the configuration's folder.
pub fn folder(config: &Path) -> PathBuf {
    config.join("workflows")
}

/// A name that a file can have on every system, as it is typed.
pub fn is_name(name: &str) -> bool {
    let reserved = |name: &str| {
        let stem = name.split('.').next().unwrap_or("").trim_end();
        let stem = stem.to_ascii_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit()
    };
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= 64
        && !name.starts_with(['.', '-'])
        && !name.ends_with('.')
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !reserved(name)
}

fn file(config: &Path, name: &str) -> Result<PathBuf, String> {
    if !is_name(name) {
        return Err(format!("{name:?} cannot be a workflow's name"));
    }
    Ok(folder(config).join(format!("{name}.json")))
}

/// Keep it. One of that name that was there is replaced.
pub fn save(config: &Path, workflow: &Workflow) -> Result<PathBuf, String> {
    let file = file(config, &workflow.name)?;
    let text = serde_json::to_string_pretty(workflow).map_err(|error| error.to_string())?;
    crate::files::write_atomic(&file, text.as_bytes())
        .map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(file)
}

pub fn load(config: &Path, name: &str) -> Result<Workflow, String> {
    let file = file(config, name)?;
    let text = std::fs::read_to_string(&file).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => format!("There is no workflow {name}"),
        _ => format!("{}: {error}", file.display()),
    })?;
    let mut workflow: Workflow =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", file.display()))?;
    // (The file's name is the one it is asked for by.)
    workflow.name = name.to_string();
    Ok(workflow)
}

/// The names of all there are, in the order of the alphabet.
pub fn names(config: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder(config))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let name = name.strip_suffix(".json")?;
            is_name(name).then(|| name.to_string())
        })
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

pub fn remove(config: &Path, name: &str) -> Result<(), String> {
    let file = file(config, name)?;
    std::fs::remove_file(&file).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => format!("There is no workflow {name}"),
        _ => format!("{}: {error}", file.display()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workflow_is_kept_found_and_removed_by_its_name() {
        let config = std::env::temp_dir().join(format!("gevrek-workflows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        assert!(names(&config).is_empty());
        let site = Workflow {
            name: "my site".to_string(),
            layout: Some(LayoutType::Space),
            windows: vec![WorkflowWindow {
                app: "beacon".to_string(),
                session: Some("site".to_string()),
                place: Some(Rect::new(-40, 0, 800, 600)),
                ..Default::default()
            }],
            extra: Default::default(),
        };
        let mut alone = site.windows[0].clone();
        alone.launch.args = vec!["--pane".to_string(), "7".to_string()];
        let started = alone.started().args;
        assert_eq!(started, ["--session", "site", "--focus-mode"]);
        alone.launch.args = started;
        assert_eq!(alone.started().args.len(), 3, "the same the next time");
        save(&config, &site).unwrap();
        assert_eq!(load(&config, "my site"), Ok(site.clone()));
        assert_eq!(site.windows[0].started().args, ["--session", "site"]);
        save(
            &config,
            &Workflow {
                name: "Alone".into(),
                ..site
            },
        )
        .unwrap();
        assert_eq!(names(&config), ["Alone", "my site"]);
        // Written by hand, with as little as it takes.
        let by_hand = r#"{"windows": [{"launch": {"program": "kitty"}}], "later": 1}"#;
        std::fs::write(folder(&config).join("hand.json"), by_hand).unwrap();
        let hand = load(&config, "hand").unwrap();
        assert_eq!((hand.name.as_str(), hand.layout), ("hand", None));
        assert_eq!(hand.windows[0].started().program, "kitty");
        remove(&config, "my site").unwrap();
        assert!(load(&config, "my site")
            .unwrap_err()
            .contains("no workflow"));
        assert!(remove(&config, "my site").is_err());
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn a_name_is_one_every_system_can_have_a_file_of() {
        for good in ["work", "my site", "caf\u{e9}", "a.b", "console", "com"] {
            assert!(is_name(good), "{good}");
        }
        for bad in [
            "", " a", "a ", "../a", "a/b", "a\\b", "c:", ".a", "-a", "a.", "nul", "COM1", "con.x",
            "a\nb",
        ] {
            assert!(!is_name(bad), "{bad:?}");
            assert!(load(Path::new("nowhere"), bad).is_err());
        }
    }
}
