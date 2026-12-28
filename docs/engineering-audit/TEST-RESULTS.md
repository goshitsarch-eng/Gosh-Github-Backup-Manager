# Test results

All commands run this session on Fedora 45 aarch64 with the
repo's zig-cc + sysroot provisioning (`. ~/build-env.sh`),
Rust 1.101.0. Baseline was commit `9c95ced`; final includes all
audit commits.

## Final gate run

```text
$ cargo fmt --all -- --check
$ cargo clippy --workspace --all-targets --locked -- -D warnings
    Finished `dev` profile (no warnings)
$ cargo test --workspace --locked
test result: ok. 11 passed   (gosh-app interaction)
test result: ok. 51 passed   (gosh-core)
test result: ok. 25 passed   (gosh-services unit)
test result: ok.  8 passed   (migration_e2e)
test result: ok.  4 passed   (verify_emissions)
test result: ok.  0 passed   (doc/integration stubs ×2)
$ cargo test --workspace --profile release-test
    (same counts, optimized)
$ cargo build --workspace --release --locked
    Finished; binary 33,249,448 bytes, sha256 81ed5a3b04be3db4…
$ cargo doc --workspace --no-deps
    Generated (no warnings)
```

Total: **99 tests** (baseline 85; +14 net: core +7, services +4,
app +3). Zero failures, zero ignored. `cargo audit`/`cargo deny`
are not installed locally; they run as the CI `audit-licenses`
job — green in run `52222040823` (existing `RUSTSEC-2026-0194`
ignore documented in `.cargo/audit.toml`).

## Regression tests added by this audit

- `filter::extreme_search_bounds_saturate_instead_of_overflowing`
- `filter::pushed_strictness_and_bound_intersection`
- `format::extreme_and_invalid_dates_are_rejected_not_wrapped`
- `profile::auto_backup_extreme_values_do_not_overflow`
- `profile::preset_unknown_keys_survive_round_trip`
- `profile::history_csv_escapes_fields` (extended: CR + formulas)
- `plan::flat_layout_does_not_prefail_on_owner`, zip-name sanitize
- `types::explicit_nulls_do_not_fail_whole_payload`
- `git::auth_host_derivation`, `git::ghe_auth_header_scopes_to_clone_host`
- `http::client_construction_installs_tls_provider`
- `archive::non_utf8_filenames_are_archived_not_fatal`
- `backup::normalize_remote_unifies_update_and_verify` (extended)
- e2e: pre-cancelled `fetch_account`; restore origin assertion
- `app::keyboard_activation_toggles_once`,
  `app::auto_backup_preserves_user_selection`,
  `app::coverage_scan_applies_asynchronously` (all new)

Each defect-class test was first run against the unfixed code:
two hard panics (filter/format overflows), one wrong-behavior
assertion (auto-backup time), one double-toggle (keyboard).

## Out-of-suite verification

- Process-group kill probe (throwaway crate in `$TMPDIR`,
  shim `git` + 60 s grandchild): cancel returned in 501 ms.
- Real GUI: 14 release launches total across benches (before 6,
  after 8 incl. a 5-run batch), fresh profiles, clean exits.
- Release-mode test failure proven pre-existing on `9c95ced`
  (clean worktree) before adding the `release-test` profile.
