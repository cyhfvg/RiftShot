//! Unit tests for update `SemVer` parsing, URL safety, and SHA-256 verification.

use super::*;

#[test]
fn sha256_matches_nist_fips_180_4_test_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );

    let mut streaming = Sha256::new();
    let chunk = [b'a'; 1000];
    for _ in 0..1000 {
        streaming.update(&chunk);
    }
    assert_eq!(
        streaming.finalize_hex(),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

#[test]
fn rejects_traversing_names_and_plaintext_asset_urls() {
    assert!(sanitize_asset_filename("../../etc/bashrc").is_err());
    assert!(sanitize_asset_filename("ok.zip").is_ok());
    let path = parse_file_url_path("file:///C:/tmp/rel.json").expect("path");
    assert_eq!(path.to_string_lossy().replace('\\', "/"), "C:/tmp/rel.json");
    assert_eq!(
        parse_file_url_path("file:///tmp/rel.json").expect("unix"),
        std::path::PathBuf::from("/tmp/rel.json")
    );
    let json = r#"{"tag_name":"v9.0.0","assets":[{"name":"RiftShot-v9.0.0-aarch64-apple-darwin.tar.gz","browser_download_url":"http://evil.example/a.tar.gz","size":10}]}"#;
    assert!(evaluate_github_release_json("0.1.0", UpdateTarget::MacOsArm64, json).is_err());
}

#[test]
fn safe_update_url_rejects_lookalike_loopback_hosts() {
    assert!(is_safe_update_url("http://127.0.0.1:8080/latest.json"));
    assert!(is_safe_update_url("http://localhost/file.zip"));
    assert!(is_safe_update_url(
        "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/a.zip"
    ));
    assert!(!is_safe_update_url("http://127.0.0.1.evil.example/a.zip"));
    assert!(!is_safe_update_url("http://localhost.evil.example/a.zip"));
    assert!(!is_safe_update_url("http://127.0.0.1@evil.example/a.zip"));
    assert!(!is_safe_update_url("http://evil.example@127.0.0.1/a.zip"));
    assert!(!is_safe_update_url("https://user@github.com/a.zip"));
    assert!(!is_safe_update_url(
        "http://127.0.0.1:80@evil.example/a.zip"
    ));
}

#[test]
fn release_asset_ignores_a_suffix_lookalike() {
    let json = r#"{
          "tag_name": "v0.2.0",
          "assets": [
            {"name": "NotRiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.0/decoy.tar.gz", "size": 9},
            {"name": "RiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.0/RiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "size": 1024}
          ]
        }"#;
    let matched = evaluate_github_release_json("0.1.5", UpdateTarget::MacOsArm64, json)
        .expect("eval")
        .asset
        .expect("exact asset");
    assert_eq!(matched.name, "RiftShot-v0.2.0-aarch64-apple-darwin.tar.gz");
    assert_eq!(matched.size, 1024);

    let decoy_only = r#"{
          "tag_name": "v0.2.0",
          "assets": [
            {"name": "NotRiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.0/decoy.tar.gz", "size": 9}
          ]
        }"#;
    let missing = evaluate_github_release_json("0.1.5", UpdateTarget::MacOsArm64, decoy_only)
        .expect("eval decoy");
    assert!(missing.asset.is_none());
}
#[test]
fn sha256_manifest_verification_accepts_valid_and_rejects_tampered() {
    let payload = b"RiftShot verified archive payload";
    let digest = sha256_hex(payload);
    let manifest = format!(
        "0000000000000000000000000000000000000000000000000000000000000000  other.zip\n{digest}  RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz\n"
    );
    let verified = verify_asset_sha256(
        &manifest,
        "RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz",
        payload,
    )
    .expect("matching digest");
    assert_eq!(verified, digest);

    let err = verify_asset_sha256(
        &manifest,
        "RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz",
        b"tampered",
    )
    .expect_err("must reject tampered archive");
    assert!(err.to_string().contains("SHA-256 mismatch"));

    let missing = verify_asset_sha256(&manifest, "missing.zip", payload)
        .expect_err("must reject missing manifest entry");
    assert!(missing.to_string().contains("does not contain"));
}

#[test]
fn semver_ordering_and_release_evaluation_work_for_both_platforms() {
    assert!(SemVer::parse("v0.1.6").unwrap() > SemVer::parse("0.1.5").unwrap());
    assert!(SemVer::parse("v0.1.6").unwrap() > SemVer::parse("0.1.6-rc.2").unwrap());
    assert!(SemVer::parse("0.1.6-rc.10").unwrap() > SemVer::parse("0.1.6-rc.2").unwrap());
    assert_eq!(
        SemVer::parse("v0.1.5+build.1").unwrap(),
        SemVer::parse("0.1.5").unwrap()
    );

    let release_json = r####"{
          "tag_name": "v0.1.6",
          "body": "### What's New\n- Manual updater with TCC preservation",
          "html_url": "https://github.com/cyhfvg/RiftShot/releases/tag/v0.1.6",
          "published_at": "2026-11-30T10:00:00Z",
          "draft": false,
          "assets": [
            {
              "name": "RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz",
              "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz",
              "size": 4123456
            },
            {
              "name": "RiftShot-v0.1.6-x86_64-pc-windows-msvc.zip",
              "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/RiftShot-v0.1.6-x86_64-pc-windows-msvc.zip",
              "size": 3123456
            },
            {
              "name": "SHA256SUMS.txt",
              "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/SHA256SUMS.txt",
              "size": 256
            }
          ]
        }"####;

    let mac = evaluate_github_release_json("0.1.5", UpdateTarget::MacOsArm64, release_json)
        .expect("mac eval");
    assert!(mac.has_update);
    assert_eq!(mac.latest_version, "0.1.6");
    assert_eq!(
        mac.asset.as_ref().map(|a| a.name.as_str()),
        Some("RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz")
    );
    assert!(mac.checksums_url.is_some());

    let win = evaluate_github_release_json("0.1.6", UpdateTarget::WindowsX64, release_json)
        .expect("win eval");
    assert!(!win.has_update);
    assert_eq!(
        win.asset.as_ref().map(|a| a.name.as_str()),
        Some("RiftShot-v0.1.6-x86_64-pc-windows-msvc.zip")
    );
}
