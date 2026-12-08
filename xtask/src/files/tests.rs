use super::*;

#[test]
fn output_directories_protect_sources_caches_and_their_ancestors() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    for name in [
        "",
        "src",
        "src/generated",
        "shared/generated",
        "dev/generated",
        "frontend",
        "frontend/scripts/generated",
        "docs",
        ".git",
        "target",
        "target/frontend-tests/output",
        "target/frontend-cache",
    ] {
        let path = root.join(name);
        assert!(
            output_directory(root, &path).is_err(),
            "must protect {}",
            path.display()
        );
    }
    for name in ["dist/test-bundle", "frontend/dist", "target/test-bundle"] {
        let path = root.join(name);
        assert_eq!(
            output_directory(root, &path).unwrap(),
            absolute(&path).unwrap()
        );
    }
}

#[cfg(unix)]
#[test]
fn output_directories_cannot_reach_sources_through_symlinks() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    fs::create_dir(root.join("src")).unwrap();
    std::os::unix::fs::symlink(root.join("src"), root.join("linked-source")).unwrap();
    for name in [
        "linked-source",
        "linked-source/new-output",
        "dist/../src/generated",
    ] {
        assert!(output_directory(root, &root.join(name)).is_err(), "{name}");
    }
}

#[test]
fn failed_publication_restores_the_current_bundle() {
    let project = tempfile::tempdir().unwrap();
    let current = project.path().join("web");
    fs::create_dir(&current).unwrap();
    fs::write(current.join("app.js"), b"current build").unwrap();
    assert!(publish(&project.path().join("missing-staging"), &current).is_err());
    assert_eq!(fs::read(current.join("app.js")).unwrap(), b"current build");
    assert!(!sibling(&current, ".previous").unwrap().exists());
}

#[test]
fn successful_publication_replaces_the_whole_bundle() {
    let project = tempfile::tempdir().unwrap();
    let current = project.path().join("web");
    let staging = project.path().join("web.next");
    fs::create_dir_all(current.join("stale-chunks")).unwrap();
    fs::write(current.join("stale-chunks/old.js"), b"old").unwrap();
    fs::create_dir(&staging).unwrap();
    fs::write(staging.join("app.js"), b"new build").unwrap();
    publish(&staging, &current).unwrap();
    assert_eq!(fs::read(current.join("app.js")).unwrap(), b"new build");
    assert!(!current.join("stale-chunks").exists());
    assert!(!staging.exists());
    assert!(!sibling(&current, ".previous").unwrap().exists());
}

#[cfg(unix)]
#[test]
fn build_inputs_reject_symlinks_and_cleanup_preserves_their_targets() {
    let project = tempfile::tempdir().unwrap();
    let input = project.path().join("assets");
    let outside = project.path().join("outside");
    fs::create_dir(&input).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep.js"), b"keep this file").unwrap();
    let link = input.join("linked");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert!(collect(&input).is_err());
    remove_directory(&link).unwrap();
    assert!(!link.exists());
    assert_eq!(
        fs::read(outside.join("keep.js")).unwrap(),
        b"keep this file"
    );
}
