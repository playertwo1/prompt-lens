//! `SourceContractTest`, `SourceStoreTest` e `SourceCacheTest`.

use super::super::cache::{CachedEntry, SourceCache};
use super::super::store::{SourceStore, StoreError};
use super::*;
use serde_json::{Value, json};
use std::fs;

fn source(id: &str, project: &str, account: &str, revision: &str) -> SourceRef {
    SourceRef {
        id: id.into(),
        project_key: project.into(),
        kind: SourceKind::Drive,
        account: AccountRef::new("google-drive", account),
        item_id: format!("file-{id}"),
        name: "Especificação".into(),
        path: None,
        revision: revision.into(),
        mime_type: DOC.into(),
        linked_at: 1000,
        read_at: None,
        container: None,
        branch: None,
    }
}

fn entry(revision: &str, content: &str) -> CachedEntry {
    CachedEntry {
        revision: revision.into(),
        content: content.into(),
        cached_at: 5000,
        truncated: false,
        first_sheet_only: false,
    }
}

#[test]
fn shared_fixtures_decode_as_declared_and_round_trip() {
    let fixtures: Value = serde_json::from_str(include_str!(
        "../../../../../docs/qa/evolucao-v1/fixtures/contratos.json"
    ))
    .unwrap();
    let mut seen = 0;
    for case in fixtures["cases"].as_array().unwrap() {
        if case["contract"] != "source" {
            continue;
        }
        seen += 1;
        let decoded = SourceRef::decode(&case["value"]);
        let outcome = match &decoded {
            Decoded::Ok(_) => "ok",
            Decoded::Future(_) => "future",
            Decoded::Invalid => "invalid",
        };
        assert_eq!(case["expect"], outcome, "{}", case["name"]);
        if let Decoded::Ok(source) = decoded {
            let again = source.encode().unwrap();
            assert_eq!(SourceRef::decode(&again), Decoded::Ok(source));
            if case["name"] != "campos-extras" {
                assert_eq!(again, case["value"]);
            }
        }
    }
    assert!(seen >= 5);
}

#[test]
fn unknown_kind_is_invalid() {
    let mut value = source("f1", "atlas", "a", "r1").encode().unwrap();
    value["kind"] = json!("dropbox");
    assert_eq!(SourceRef::decode(&value), Decoded::Invalid);
}

#[test]
fn projects_are_isolated_and_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sources.json");
    let store = SourceStore::open(file.clone());
    assert_eq!(store.load_state(), &StoreLoadState::Ready);
    let (atlas, boreal) = (
        source("s1", "atlas", "a", "r1"),
        source("s2", "boreal", "a", "r1"),
    );
    store.link(&[atlas.clone(), boreal.clone()]).unwrap();
    assert_eq!(store.unlink("boreal", "s1"), Ok(false));

    let updated = SourceRef {
        revision: "r2".into(),
        ..atlas.clone()
    };
    assert_eq!(store.replace(&updated, "outra"), Ok(false));
    assert_eq!(store.replace(&updated, "r1"), Ok(true));
    let reopened = SourceStore::open(file.clone());
    assert_eq!(reopened.list_for("atlas"), [updated]);
    assert_eq!(reopened.list_for("boreal"), [boreal]);
    assert_eq!(reopened.unlink("atlas", "s1"), Ok(true));
    assert!(SourceStore::open(file).list_for("atlas").is_empty());
}

#[test]
fn corrupt_file_is_preserved_and_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sources.json");
    for (index, broken) in ["{ quebrado", r#"{"schema":0,"sources":[]}"#]
        .iter()
        .enumerate()
    {
        fs::write(&file, broken).unwrap();
        let store = SourceStore::open(file.clone());
        let backup = dir
            .path()
            .join(format!("sources.json.ilegivel.{}", index + 1));
        assert_eq!(
            store.load_state(),
            &StoreLoadState::RecoveredFromCorrupt(backup.clone())
        );
        assert_eq!(fs::read_to_string(backup).unwrap(), *broken);
        assert!(!store.is_read_only());
    }
    assert_eq!(files(dir.path()).len(), 2);
}

#[test]
fn unreadable_and_future_files_stay_intact_and_read_only() {
    let dir = tempfile::tempdir().unwrap();
    // Uma pasta no lugar do arquivo faz a leitura falhar sem dizer nada sobre o conteúdo.
    let folder = dir.path().join("pasta.json");
    fs::create_dir(&folder).unwrap();
    let store = SourceStore::open(folder.clone());
    assert_eq!(store.load_state(), &StoreLoadState::Unreadable);
    assert!(folder.is_dir());

    let file = dir.path().join("sources.json");
    let future = r#"{"schema":99,"sources":[],"campoFuturo":true}"#;
    fs::write(&file, future).unwrap();
    let store = SourceStore::open(file.clone());
    assert_eq!(store.load_state(), &StoreLoadState::FutureSchema(99));
    assert_eq!(
        store.link(&[source("s1", "atlas", "a", "r1")]),
        Err(StoreError::ReadOnly)
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), future);
}

#[test]
fn copies_are_sealed_hashed_and_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SourceCache::new(dir.path().join("cache"), Arc::new(XorCipher));
    let atlas = source("s1", "atlas", "conta-a", "rev-1");
    let marker = "MARCADOR-PRIVADO-7f3a";
    assert!(cache.put(&atlas, &entry("rev-1", marker)).unwrap());
    assert_eq!(cache.get(&atlas).unwrap().content, marker);
    assert!(!format!("{:?}", cache.get(&atlas)).contains(marker));
    for other in [
        source("s1", "boreal", "conta-a", "rev-1"),
        source("s1", "atlas", "conta-b", "rev-1"),
        source("s1", "atlas", "conta-a", "rev-2"),
    ] {
        assert_eq!(cache.get(&other), None);
    }
    let stored = files(dir.path());
    assert_eq!(stored.len(), 1);
    let path = stored[0].to_string_lossy();
    assert!(!path.contains("atlas") && !path.contains("file-s1") && !path.contains("rev-1"));
    assert!(!String::from_utf8_lossy(&fs::read(&stored[0]).unwrap()).contains(marker));

    let tricky = SourceRef {
        item_id: "../../etc/passwd".into(),
        project_key: "..".into(),
        ..atlas
    };
    let file = cache.entry_file(&tricky, "../rev");
    assert!(file.starts_with(dir.path().join("cache")));
    assert!(!file.to_string_lossy().contains(".."));
}

#[test]
fn copies_respect_the_limits() {
    let dir = tempfile::tempdir().unwrap();
    let cache =
        SourceCache::new(dir.path().join("cache"), Arc::new(XorCipher)).with_limits(300, 400);
    let (first, second) = (
        source("s1", "atlas", "a", "r1"),
        source("s2", "atlas", "a", "r1"),
    );
    assert!(!cache.put(&first, &entry("r1", &"x".repeat(300))).unwrap());
    assert!(cache.put(&first, &entry("r1", &"a".repeat(120))).unwrap());
    assert!(cache.put(&second, &entry("r1", &"b".repeat(120))).unwrap());
    assert!(cache.total_bytes() <= 400);
    assert_eq!(cache.get(&first), None);
    assert!(cache.get(&second).is_some());
}

#[test]
fn revocation_delivers_nothing_until_access_returns() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SourceCache::new(dir.path().join("cache"), Arc::new(XorCipher));
    let (one, two, other) = (
        source("s1", "atlas", "a", "r1"),
        source("s2", "boreal", "a", "r1"),
        source("s1", "atlas", "b", "r1"),
    );
    for source in [&one, &two, &other] {
        assert!(cache.put(source, &entry("r1", "texto")).unwrap());
    }
    cache.mark_revoked(&one);
    assert_eq!(cache.get(&one), None);
    assert!(!cache.put(&one, &entry("r1", "novo")).unwrap());
    assert!(cache.get(&two).is_some());
    cache.mark_account_revoked(&two.account);
    assert_eq!(cache.get(&two), None);
    assert!(cache.get(&other).is_some());
    cache.restore_account(&one.account);
    assert!(!cache.is_revoked(&one) && !cache.is_revoked(&two));
    assert_eq!(cache.get(&two), None, "a cópia não volta");
}
