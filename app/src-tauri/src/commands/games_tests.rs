use tauri::async_runtime::block_on;

use super::*;
use crate::jobs::test_page::Page;
use crate::test_state::state;

/// Without a cache it would be the built-in one, which takes seconds to unpack.
#[test]
fn a_downloaded_database_has_the_time_of_its_check() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("savekeeper-data/cache");
    std::fs::create_dir_all(&cache).unwrap();
    let yaml = include_str!("../../../../fixtures/samples/ludusavi/manifest-mini.yaml");
    let file = cache.join("ludusavi-manifest.yaml");
    std::fs::write(&file, yaml).unwrap();
    let checked = OffsetDateTime::from_unix_timestamp(1_000_000).unwrap();
    let file = std::fs::File::options().write(true).open(file).unwrap();
    file.set_modified(checked.into()).unwrap();

    let page = Page::new(state(dir.path()));
    let info = block_on(get_manifest_info(page.state())).unwrap();
    assert!(info.games > 0);
    assert_eq!(info.checked_at, Some(checked));
    assert_eq!(info.embedded_date, None);
}
