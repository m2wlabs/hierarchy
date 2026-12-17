//! Real OS-keychain integration test.
//!
//! Ignored by default because it touches the machine's credential store:
//!     cargo test -p hierarchy-hub --test keychain -- --ignored

use hierarchy_hub::security::Secret;
use hierarchy_hub::security::keychain::KeychainStore;
use hierarchy_hub::security::secret_store::SecretStore;

#[test]
#[ignore = "touches the real OS keychain; run with --ignored"]
fn real_keychain_round_trip() {
    let store = KeychainStore::new("com.hierarchy.app.test").expect("keychain unavailable");
    let name = format!("throwaway-{}", uuid::Uuid::now_v7());

    store
        .set(&name, Secret::new(b"hunter2".to_vec()))
        .expect("write failed");
    let read = store.get(&name).expect("read failed").expect("missing");
    assert_eq!(read.expose_secret(), b"hunter2");

    store.delete(&name).expect("delete failed");
    assert!(store.get(&name).expect("read failed").is_none());
}
