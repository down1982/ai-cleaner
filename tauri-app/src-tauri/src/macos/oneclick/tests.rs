use super::*;

#[test]
fn app_children_are_bound_to_the_exact_package() {
    let a = evidence::Activity {
        processes: vec![
            (
                10,
                1,
                "/Applications/Sample.app/Contents/MacOS/Sample".into(),
            ),
            (11, 10, "/usr/bin/python3".into()),
            (
                12,
                1,
                "/Applications/Sample.app.old/Contents/MacOS/Sample".into(),
            ),
            (13, 1, "/usr/bin/osascript".into()),
            (14, 13, "/runtime/python".into()),
        ],
        files: vec![(12, "/runtime/server".into())],
    };
    let owned = a.owned(
        &[Path::new("/Applications/Sample.app")],
        std::iter::once(13),
    );
    assert_eq!(owned, BTreeSet::from([10, 11, 13, 14]));
    assert!(a.used(Path::new("/runtime"), &owned));
    assert!(!a.used(Path::new("/Applications/Sample.app"), &owned));
}

#[test]
fn internal_hardlinks_only_allow_reversible_isolation() {
    let f = crate::tests::Fixture::new();
    let r = f.path.join("service");
    fs::create_dir(&r).unwrap();
    fs::write(r.join("tool"), b"local").unwrap();
    fs::hard_link(r.join("tool"), r.join("alias")).unwrap();
    assert_eq!(evidence::guard_tree(&r, false, false), None);
    assert!(evidence::guard_tree(&r, true, false).is_some());
    fs::hard_link(r.join("tool"), f.path.join("consumer")).unwrap();
    assert!(evidence::guard_tree(&r, false, false).is_some());
}
