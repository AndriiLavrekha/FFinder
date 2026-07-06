use std::path::PathBuf;

use ffinder_folder_index::{
    FolderConfigStoreError, FolderRootConfig, FolderRootConfigStore, FolderRootId, FolderRule,
};

#[test]
fn folder_root_config_store_roundtrips_project_owned_text() {
    let config = FolderRootConfig::new(
        FolderRootId::new("docs-root").unwrap(),
        PathBuf::from("D:/shared/docs"),
    )
    .with_include_rules(vec![FolderRule::suffix(".md").unwrap()])
    .with_exclude_rules(vec![
        FolderRule::prefix("target/").unwrap(),
        FolderRule::name("private.tmp").unwrap(),
    ]);
    let mut store = FolderRootConfigStore::new();
    store.add(config).expect("root added");

    let encoded = store.to_text();
    let decoded = FolderRootConfigStore::from_text(&encoded).expect("store decodes");

    assert_eq!(decoded.roots(), store.roots());
    assert_eq!(
        encoded,
        "ffinder-folder-roots-v1\n\
root\tdocs-root\tD:/shared/docs\n\
include\tsuffix\t.md\n\
exclude\tprefix\ttarget/\n\
exclude\tname\tprivate.tmp\n\
end\n"
    );
}

#[test]
fn folder_root_config_store_rejects_duplicate_ids_without_mutation() {
    let mut store = FolderRootConfigStore::new();
    store
        .add(FolderRootConfig::new(
            FolderRootId::new("docs-root").unwrap(),
            PathBuf::from("D:/one"),
        ))
        .expect("first root added");

    let error = store
        .add(FolderRootConfig::new(
            FolderRootId::new("docs-root").unwrap(),
            PathBuf::from("D:/two"),
        ))
        .expect_err("duplicate id rejected");

    assert_eq!(error, FolderConfigStoreError::DuplicateRootId);
    assert_eq!(store.roots().len(), 1);
    assert_eq!(store.roots()[0].root_path(), PathBuf::from("D:/one"));
}

#[test]
fn folder_root_config_store_removes_roots_by_id() {
    let mut store = FolderRootConfigStore::new();
    let id = FolderRootId::new("docs-root").unwrap();
    store
        .add(FolderRootConfig::new(id.clone(), PathBuf::from("D:/one")))
        .expect("root added");

    assert!(store.remove(&id));
    assert!(store.roots().is_empty());
    assert!(!store.remove(&id));
}

#[test]
fn folder_root_config_store_rejects_malformed_text() {
    assert_eq!(
        FolderRootConfigStore::from_text("not-ffinder\n").expect_err("bad header rejected"),
        FolderConfigStoreError::UnknownFormat
    );
    assert_eq!(
        FolderRootConfigStore::from_text("ffinder-folder-roots-v1\ninclude\tsuffix\t.txt\nend\n")
            .expect_err("rule without root rejected"),
        FolderConfigStoreError::InvalidRecord
    );
}
