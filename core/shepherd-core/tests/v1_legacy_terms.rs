use std::fs;
use std::path::{Path, PathBuf};

// MVP shapes replaced by stable v1: a project-wide review gate, decomposition edges and epics as a task type.
const LEGACY: [&str; 4] = [
    "review_gate",
    "reviewgate",
    "decomposition",
    "tasktype::epic",
];

const SCANNED: [&str; 4] = ["core", "openapi", "scripts", "tests"];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if path.is_dir() {
            if name != "target" && name != "node_modules" && name != "generated" {
                sources(&path, found);
            }
        } else if [".rs", ".sql", ".yaml", ".ts", ".sh"]
            .iter()
            .any(|ext| name.ends_with(ext))
        {
            found.push(path);
        }
    }
}

fn hits(text: &str) -> Vec<String> {
    text.lines()
        .map(str::to_lowercase)
        .filter(|line| {
            LEGACY.iter().any(|term| line.contains(term))
                || (line.contains("task_type")
                    && (line.contains("'epic'") || line.contains("\"epic\"")))
        })
        .collect()
}

#[test]
fn no_live_code_carries_mvp_workflow_terms() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let this = Path::new(file!()).file_name().unwrap();
    let mut files = Vec::new();
    for dir in SCANNED {
        sources(&root.join(dir), &mut files);
    }
    assert!(files.len() > 300, "scanned only {} files", files.len());
    let found: Vec<String> = files
        .iter()
        .filter(|path| path.file_name() != Some(this))
        .flat_map(|path| {
            hits(&fs::read_to_string(path).unwrap())
                .into_iter()
                .map(move |line| format!("{}: {}", path.display(), line.trim()))
        })
        .collect();
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn the_scan_recognizes_each_mvp_shape() {
    for probe in [
        "pub review_gate: bool,",
        "fn ReviewGate()",
        "CHECK (type IN ('decomposition', 'depends_on'))",
        "if task.task_type == TaskType::Epic {",
        "task_type: \"epic\",",
    ] {
        assert_eq!(hits(probe).len(), 1, "{probe}");
    }
    assert!(hits("level: \"epic\", owner_kind IN ('project','epic','task')").is_empty());
}
