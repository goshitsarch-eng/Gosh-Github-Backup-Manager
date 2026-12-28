# Lifecycle auditor — static analysis (no GUI launched)

Scope read in full: `crates/gosh-app/src/main.rs`, `app.rs` (2925 lines),
`pages.rs` (1971), `components/text_input.rs` (888) + `components/mod.rs`;
`crates/gosh-services/src/{archive,backup,github,git,http,notify,oauth,store,timeutil,lib}.rs`;
`crates/gosh-core/src/profile.rs` (1116) + `types.rs`. Cited supporting bodies:
`crates/gosh-core/src/plan.rs:1-120`, `filter.rs:390-449`.
Method: source inspection only. RSS/heap numbers are **scaling estimates**
(O-notation), not measured. GPUI-framework-internal retention (text shaping
cache, texture/image cache, executor queues) cannot be seen in this source
and is flagged unresolved where relevant.

## Headline

No classic strong-reference cycle and no per-navigation accumulation was
found: there is exactly **one** `AppView` entity for the app's life, pages
are a discriminant rendered on demand, and all long work is on detached
`std::thread`s feeding GPUI tasks. The memory risks are instead
(1) unbounded `async_channel`s carrying **full O(repos) snapshots** for
backup/verify, with verify additionally cloning its growing row list per
repo (O(repos²) traffic, O(repos²) queue retention if the UI lags);
(2) whole-account duplication along the backup pipeline
(`account.repos` → cloned batch → `plan()` clones again → rows/snapshots);
(3) retained-after-use caches on the monolithic `AppView`
(`snapshot.rows`, `verify_rows`, four per-repo indexes) that survive page
navigation and, partially, disconnect; (4) per-render/per-keystroke deep
clones (`GitHubRepo::clone` per visible row, `plan()` cloning every repo
just to compute coverage). History and git output are properly bounded;
the ZIP writer streams. Nothing here explains a fixed 160–198 MiB idle
RSS by itself at the Connect screen (account is `None`, buffers empty);
that baseline is framework/binary/font territory — see Unresolved.

Estimate basis (labelled estimate): `GitHubRepo` (`types.rs:64-118`) is
~25 fields, ~15 heap `String`s/`Option<String>`s + `topics: Vec<String>` +
nested owner/license — roughly 0.4–0.8 KiB heap per repo typical API
payload. 1,000 repos ≈ 0.5–1 MiB per full copy; every pipeline stage that
clones the set multiplies that, and glibc may not return churned heap to
the OS (RSS high-water retention), which is how churn becomes RSS.

## (1) GPUI ownership: one monolith, pages are not entities

| file:line | pattern | scaling | class | fix sketch + risk |
|---|---|---|---|---|
| `app.rs:199-252` (`AppView` struct), `app.rs:2507-2514` (render match), `main.rs:80-90` | Single `AppView` entity owns **all** page state for app lifetime: `account: Option<Account>` (232), `snapshot: EngineSnapshot` (245), `verify_rows` (214), `detail` (206), `selected/filtered/repo_index_by_id/backed_up` (209,239-241), `profile+store` (220-221), 7 `Entity<TextInput>` (203,210,217,234-237), `icon: Arc<Image>` (250). `Page` is a Copy enum (37-44); render builds only the current page's element tree. No per-page view entities exist, so navigating away frees **nothing** except the element tree. Off-page `TextInput`s stay allocated (with `last_layout/last_bounds`, `text_input.rs:57-58`) even when their page is not rendered. | O(1) pages × O(repos) retained state | by-design cache (retention), small at idle | Accept for a single-window app; if RSS-after-disconnect matters, clear caches in `logout` (below) rather than splitting entities (high refactor risk, low payoff). |
| `app.rs:251,349-424` | `_subscriptions: Vec<Subscription>` holds 8 subs for app life: 7 `cx.subscribe(_in)` on the text inputs (350,362,370,381,396,404,412) + 1 `cx.observe_window_appearance` (421). Live by design while `AppView` lives; dropped with it. Callbacks capture no `Entity` clone (they receive `this` from GPUI). | O(1) | by-design | None. Note `destination_input` handler (370-380) calls `refresh_coverage()`+`recompute_filtered()` **per keystroke** — see finding (3) coverage clone. |
| `main.rs:82-86` | `on_window_should_close` correctly captures `view.downgrade()` (WeakEntity), `unwrap_or(true)` on dead view. **Checked all similar closures**: every other handler is `cx.listener(...)` (GPUI binds the subscriber weakly): root `on_action/on_key_down` (`app.rs:2560-2562`), buttons/checkboxes/dropdown (`app.rs:2124-2134,2194-2204,2289-2316`), `TextInput` actions (`text_input.rs:836-853`), detail drawer (`app.rs:662-665,778-780`), tooltip closure (`pages.rs:767-773`, captures a cloned `String` + Copy palette, creates a transient entity per hover). No closure in app/pages/text_input captures a strong `Entity<AppView>` or `Rc<AppView>`; `TextInput` holds no back-reference (`TextElement{input: Entity<TextInput>}` at `text_input.rs:621-622,879` is per-frame; paint writes `ShapedLine` **into the input itself** 816-820). No cycle found: `AppView → Entity<TextInput>` one-way; GPUI subscription/listeners-upgrade-via-weak is framework behaviour (inferred, not in-source). | O(1) | not a leak | None. Keep `downgrade()` pattern mandatory for any future raw window callbacks. |
| `app.rs:2083-2105,2124-2134` (button), `2172-2204` (checkbox), `2269-2319` (dropdown items) | Per-render element listeners: each element clones its `UiAction` twice (click+key) and GPUI rebuilds the element tree every frame, so listener closures churn per render but are discarded with the tree; IDs are stable (`("dropdown-root", kind)`, row `index`), so GPUI element state is replaced, not accumulated. | O(visible elements) churn | by-design churn | None for retention; CPU cost only. |
| `text_input.rs:46-64,816-820` | Each `TextInput` retains last `ShapedLine` + bounds forever (until repaint). 7 inputs × 1 line = O(1) and tiny — **except** the secret token field and any field with long pasted content keep one shaped line sized to content. GPUI's own shaping/glyph cache keyed by line may retain more (framework, unresolved). | O(1) × line length | by-design | Clear `last_layout` when content set empty — trivial, negligible gain, skip. |

## (2) Async lifetimes, channels, workers, buffers

All `cx.spawn_in(...).detach()` sites (handle dropped → task runs until
its loop notices entity death via `update_in` Err, or natural end):
scheduler `app.rs:433-448`, login `887-896`, OAuth start `981-1007`,
OAuth ticker `1012-1031`, OAuth poller `1046-1105`, folder picker
`1188-1204`, restore `1252-1264`, verify `1497-1527`, backup
`1588-1617`. Detached `std::thread::spawn` workers pair with each.

| file:line | pattern | scaling | class | fix sketch + risk |
|---|---|---|---|---|
| `app.rs:1489-1496` + `backup.rs:500-515` (**worst finding**) | Verify: producer thread calls `verify_backups`, which after **each** repo sends `rows.clone()` — the entire growing `Vec<VerifyRow>` (`backup.rs:512`) — into **`async_channel::unbounded`** (1489) via `send_blocking` (never blocks). Consumer (`app.rs:1497-1527`) assigns `this.verify_rows = rows` per event. If the UI consumer lags the producer (slow fsck is producer-paced, so lag is normally small — but a busy/stalled frame loop, window hidden, or slow render under software rendering makes it unbounded), queued messages retain Σ₁..n rows = **O(n²/2) `VerifyRow`s incl. two Strings each** in the channel. Even in the fast path it is O(n²) clone traffic for n repos (1,000 repos → ~500k row-clones). | O(n²) traffic; O(n²) worst-case retention | leak-class (unbounded queue) + waste | Send only the new row / delta, or use `bounded(1)` latest-wins (try_send, drop superseded) and append consumer-side. Risk: low; `VerifyRow` already carries `repo_id`+index order. Same fix shape as backup below. |
| `app.rs:1579-1586` + `backup.rs:130-145` | Backup: `async_channel::unbounded::<BackupEvent>`; engine `emit()` clones the **full** `state.rows` Vec + message into an `EngineSnapshot` per notification (`backup.rs:136-137`). Producer pacing: main engine loop emits on every worker ping **and every 500 ms timeout** (168-178), and every 120 ms during ZIP (242-258) — so an idle-paused 1,000-repo run clones O(n) rows ~2×/s (8.3×/s in ZIP) for no user-visible change, and a lagging consumer accumulates unbounded full snapshots O(n × queued events). Internal worker→engine channel is well designed in contrast: `sync_channel::<()>(64)` + `try_send` drops/coalesces pings (`backup.rs:149,302-305`). | O(n) per emit, unbounded queue | leak-class queue; by-design-but-wasteful emit cadence | Make app channel `bounded(1)` with `try_send`+replace-latest semantics in the `on_change` closure (snapshot is state, not events — losing intermediates is harmless), and/or emit on timeout only if rows/message changed. Risk: low-medium (must keep final `running=false` emit reliable — `backup.rs:289` — use blocking send for final). |
| `app.rs:880-896,975-1007,1061-1105,1247-1264` | Login / OAuth-start / OAuth-poll / restore: `async_channel::bounded(1)` + detached thread `send_blocking`. Correct backpressure; at most 1 result retained. **But no cancellation reaches the thread**: `auth_generation` bump (`876,971,1127,1144`) only makes the consumer discard (`908-910,987-989`); the login thread keeps paginating `fetch_account` (up to 1000 pages × ≤30 s timeout, `github.rs:87-126`, `http.rs:121`) holding token + accumulated `repos` Vec, then blocks/fails on send. `busy` flag prevents a second login while one runs (872), but after failure clears `busy`, a retry can overlap a still-running zombie thread → 2× http bodies + 2× repo vecs transiently. OAuth poller thread: 1 request ≤30 s. | O(repos) per zombie login, time-bounded by paginator | by-design-ish; bounded time, unbounded-ish duration | Thread a `&AtomicBool` (or generation check) into `fetch_account` page loop; cheap, low risk (loop already breaks on error). Poller/ticker already self-terminate on generation mismatch within ≤1 interval+request (`1017-1028,1052-1057`). |
| `app.rs:433-448` | Auto-backup scheduler: infinite 60 s loop, `.detach()`, exits only when `update_in` fails (entity/window gone). Holds a `WeakEntity`-style `this` only. | O(1) forever | by-design | Store the `Task<()>` handle if explicit stop ever needed; none now. |
| `backup.rs:150-163,179-181` workers; `231,259` ZIP thread; `git.rs:98-122,150-170` pipe readers; `notify.rs:49-51` reaper | Backup spawns `max_concurrent.clamp(1,8)` OS threads (150), each may spawn git child + 2 reader threads (`git.rs:99-104`, joined 120-122). All backup/ZIP handles **joined** (179-181, 259) — no detached accumulation across runs; threads die with the run. Stacks are virtual reservation (~8 MiB/thread default, est.) not RSS unless touched. Notify reaper thread is detached and unbounded-time if `notify-send` hangs (47-51) — O(1), once per finished backup. Reader threads: joined after every git call, but `join` waits for pipe EOF — bounded by child lifetime/kill-on-cancel (`git.rs:110-114`). | O(workers)=O(1..8) threads per run | by-design | None. Note pause loop `backup.rs:308-310` sleep-polls 200 ms forever while paused — thread retained by design while paused. |
| `github.rs:21-26,88-107` account buffers | `Account{repos,orgs,events,warnings,unavailable}` retained whole in `AppView.account` for session. Repos capped at 1000 pages×100 = **100k repos** (87) → worst-case retained O(100k) rows, est. 50–100 MiB (labelled estimate from §Headline basis) — a hostile fixture/endpoint, not realistic GitHub (per_page=100, real accounts ≪). Events ≤20 (133), orgs 1 page (130). `parse_array` clones each `serde_json::Value` item before `from_value` (57) — transient O(page). | O(repos) by-design; hard cap 100k | by-design cache | Realistic accounts (≤ few k repos) ⇒ ~1–4 MiB. Lower page cap or stream-to-plan only if hostile-endpoint case matters — server already trusted-ish; low priority. |
| `profile.rs:23,811-814` history; `backup.rs:278-288,204-210` failed names | `backup_history` capped at **50** entries (`push_history` truncate) — good. **But each entry's `failedRepos: Vec<String>` is uncapped** (`backup.rs:204-209` collects every failed repo name into the raw JSON entry, `profile.rs:617,628`). A 100k-repo run failing everywhere stores 100k names (~2–4 MiB est.) in the entry, retained for app life and cloned on **every** `persist()`→`to_json()` (see (5)). | O(50 × failed) retained | by-design with unbounded tail | Cap stored failed names (e.g. first 100 + count) at `HistoryEntry::new` — changes file contents vs Godot parity; medium compatibility risk, note in parity matrix if done. |
| `profile.rs:442-443,554; app.rs:550-555,1351` presets | `filter_presets` and `backup_presets` (each with `repos: Vec<String>` full names, `profile.rs:390`) grow by user action with **no count cap**; `save_preset`/`save_backup_preset` push unconditionally (dedupe by name only). Retained in `Profile` for life + serialized whole on each persist. User-controlled, realistically tiny. | O(presets × repos) user-paced | by-design | Optional cap (e.g. 100 presets) — parity risk, skip unless benchmark shows profile bloat. |
| `app.rs:1483,1502` verify retention; `1147-1164` logout teardown | `verify_rows.clear()` at verify start keeps **capacity** (Vec::clear does not release allocation). `logout()` (1134-1165) clears `account, selected, snapshot(=default, drops rows vec), filtered.clear(), repo_index_by_id.clear(), device, current_token` — but does **not** clear `verify_rows`, `backed_up` (209), `detail` (a full cloned `GitHubRepo`, 176-181/599-603), `plan_preview`, `verify_control`, or shrink any cleared Vec capacities. Disconnect is disabled only while `backup_running` (`pages.rs:112,1874`), **not** while `verify_running`, so disconnect-during-verify leaves the verify thread running into a detached consumer that keeps repopulating `verify_rows`. | O(eligible repos) retained after disconnect | leak-class (retention after intended teardown), bounded by last run size | In `logout`: `verify_rows = Vec::new()`, `backed_up.clear()+shrink_to_fit` (or assign new), `detail=None`, `plan_preview=None`, cancel `verify_control`; disable disconnect while `verify_running` too (mirror backup). Low risk — all fields are page-local caches. |

## (3) Cloning / duplication

| file:line | pattern | scaling | class | fix sketch + risk |
|---|---|---|---|---|
| `app.rs:1423-1428,1537-1542,1469-1474` → `plan.rs:59` → `backup.rs:103-119,121-128` | Backup pipeline holds **three full copies** of the selected set simultaneously: `AppView.account.repos` (canonical) + cloned `batch: Vec<GitHubRepo>` (1540-1542) + `plan()` clones each repo again into `PlannedRepo{repo}` (plan.rs:59) wrapped in `Arc<Vec<…>>` (backup.rs:126) for workers — plus per-row `full_name.clone()` into `BackupRow`s (115) and the initial UI `snapshot` rows (app.rs:1559-1571). Peak during run ≈ 3× selected-set heap + rows. `toggle_plan_preview` (1423) and `start_verify` (1469) clone the batch the same way (preview then drops it — churn only). | 3× O(selected) peak | by-design duplication (ownership for threads) | `PlannedRepo` could borrow/share `Arc<GitHubRepo>` or store only owned fields workers need (id, clone_url, path, pre_failed). Medium refactor (plan API used by coverage too — see next). Payoff only for multi-thousand-repo selections. |
| `plan.rs:77-86` + `app.rs:851-858,370-380,802-812` (**per-keystroke**) | `refresh_coverage()` calls `backed_up_ids(&account.repos,&options)` which calls **`plan(repos,…)` — deep-cloning every `GitHubRepo`** (plan.rs:59) plus a `HashSet<String>` of lowercased paths — merely to stat each destination path. Called on: every destination-input keystroke (370-380 subscription), every `go()` to Dashboard/Repositories (804-807), login finish, backup finish, verify finish, preset apply. For 1,000 repos: ~1,000 deep clones + 1,000 `stat`s **per keystroke** in the destination field. Retention transient, but allocator churn → RSS high-water + UI-thread jank (runs on GPUI thread). | O(repos) clone+stat per keystroke/event | waste (not a leak) | Compute paths without cloning repo (iterate `&repo` fields directly, as `plan`'s path logic is 3 lines, plan.rs:39-44). Low risk, biggest CPU/churn win in this audit. |
| `pages.rs:685,761,764-765` table; `1034,1166,1187` grid | `uniform_list` virtualizes (only visible range built — good), but per visible row: full `repo.clone()` (685/1034, deep: ~15 Strings + topics + owner + license) → then `full_name.clone()` again (761) & `description.clone()` captured into tooltip closure (764-773). The clone exists only to satisfy the processor borrow while building handlers that capture just `repo.id` (687-688). Retained retention = 0 (rows dropped on scroll/repaint), but per-frame churn O(visible × repo-size) and tooltip closures hold description clones in element state for visible rows. | O(visible) churn, O(1) retained | waste | Extract `id/full_name/description/language` as small `String`/`&str`-copied fields instead of cloning the struct. Low risk. |
| `pages.rs:516-525,833-843,889` + `filter.rs:422-444` | `render_repositories` rebuilds `owners()`+`languages()` every render: O(repos) scan with `Vec::contains` O(owners) (quadratic in distinct owners, tiny in practice), allocating a `String` per distinct owner/language (`filter.rs:426,437 clone/to_string`) + `preset_options` name clones + `columns_now.clone()` (889, ≤5 strings). All transient per render; dropdown menu then clones each option twice (`app.rs:2271-2272`) and instantiates **all** options as elements when open (2269) — O(distinct owners) elements for a 1,000-repo account with hundreds of owners. | O(repos) per render transient; O(owners) element churn when dropdown open | waste | Cache owner/language lists in `AppView`, rebuilt in `rebuild_repo_index` (app.rs:860-868). Low risk. |
| `app.rs:588,591-603` detail drawer; `671-747` drawer render | `show_repo_detail` clones the repo once into `RepoDetail` (retained until closed — O(1) repo, fine). Drawer render clones fields repeatedly per render (full_name 671, description 676, branch 686, clone_url 699, html_url→action 729, clone_url→action 738) — O(1) small. | O(1) | by-design | None. |
| `app.rs:926-935` + `github.rs:31-42` refresh | `finish_login`: new `Account` + on partial failure `clone_from(previous)` per unavailable section (github.rs:37-39) → peak 2× repos until old account dropped at assignment (933). Token duplicated: `current_token.clone_from(&token)` + `profile.set_token(Some(token))` (934-935) — 2 copies for life, O(token) trivial, intentional (934 comment). `selected.retain` scans repos×selected O(r·s) worst (931-932) — CPU only. | 2× O(repos) transient peak | by-design | None realistic. |
| Indexes `app.rs:209,239-241,833-847,860-868` | Four co-resident per-repo structures: `account.repos` Vec + `filtered: Vec<usize>` (views into it, rebuilt per filter — `filter_repos` returns sorted `Vec<&GitHubRepo>` then mapped to indices, transient O(r) refs 838-846) + `repo_index_by_id: HashMap<i64,usize>` O(r) + `selected: HashSet<i64>` O(sel) + `backed_up: HashSet<i64>` O(backed) (+ dashboard recomputes `repo_stats` and parses every `pushed_at` per render, `pages.rs:283-287,384-393` — CPU, no retention). All O(r) small-constant (≈32–64 B/entry est. → ~0.2 MiB at 1k repos). | O(repos) small constants, lifetime | by-design cache | None. `shrink_to_fit` questions are noise at this scale. |
| `text_input.rs:95-97,519-521,143-149` | `text()` allocs a `String` per call; subscriptions call it per keystroke (`app.rs:356,364,374,385-391,530,1321`); `replace_text_in_range` rebuilds whole content per keystroke (prefix+insert+suffix, 519-521) — O(content) each, content is single-line user input, trivial. Secret `display_text` allocates `•`-repeat per paint/bounds query (144-145). | O(input len) churn | by-design | None. |
| `app.rs:1553-1554,852,591` options/token clones | `BackupOptions` cloned into engine (`Arc`, backup.rs:127), coverage (852), detail (591); token `String` cloned into worker thread (1554) + retained in `current_token` + `profile` (above). All O(1)-ish (options includes `exclude_patterns: Vec<String>`). | O(1) | by-design | None. |

## (4) Close / teardown paths

| file:line | pattern | scaling | class | fix sketch + risk |
|---|---|---|---|---|
| `app.rs:1645-1654` `should_close`; `1775-1783` StopAndQuit; `1636-1639` quit-after | Window close during **backup**: blocked; confirm dialog → `cancel.store(true)` (1778) → engine kills active git children (`git.rs:110-114`), skips queue, ZIP phase skipped if cancelled before start (`backup.rs:214-216`) or aborted per-chunk/per-file in archive (`archive.rs:108-115,156-171`, temp file removed 60-63) → `backup_finished` → `cx.quit()`. Memory: process exits; engine `Arc<Shared/PlannedRepo>` dropped with threads joined (179-181). Correct. Note comment at 107 says “Active clones will finish” but code actually kills git children — doc/behaviour mismatch, not memory. | O(selected) until engine ends, then exit | correct | Fix stale copy only. |
| `app.rs:1645-1654` (omission) | `should_close` checks **only** `backup_running`. Close during verify / login / OAuth poll / restore / folder-pick proceeds: window+`AppView` drop; GPUI tasks cancelled or orphaned (consumer `update_in` starts failing); **detached std threads keep running to natural completion** — verify keeps fsck-ing sequentially with `planned` clones retained (`backup.rs:505-515`), login keeps paginating, restore keeps cloning — sending into dropped channels (ignored). `QuitMode::LastWindowClosed` (`main.rs:56`) then exits the process, which truncates those threads at exit. Practical retention = until process exit (single-window app), so impact is bounded — but if a second window is ever opened, these become true orphans. `verify_control` cancel is unreachable after view drop, so verify cannot be stopped by close. | O(repos) for thread lifetime; process-exit bounded | gap (low severity today) | In `should_close`, mirror backup: if `verify_running`, set verify cancel + defer (or just cancel and allow close, accepting thread finishes fsck read-only). For login/OAuth, generation bump already discards results. Low risk. |
| `app.rs:1988-1991,2396-2399` detail/Esc; `1760-1763` dialog cancel; `1196` folder cancel | Dialog close drops only Copy enum. Detail close `detail=None` releases the cloned repo — good. Folder-picker cancel (`Ok(Ok(None)) => {}` 1196) does **not** clear `pending_restore` (1965-1966) — a stale `(PathBuf,String)` O(1) retained, consumed only by a later RestoreInto purpose (1241 `take()`). Harmless but stale. `go()` (802-812) on navigation clears only feedback+dropdown: snapshot/verify/detail/plan_preview all survive page switches by design (monolith, §1). | O(1) stale | minor | Clear `pending_restore` on picker cancel — 1 line, no risk. |
| `app.rs:1134-1165` logout (see also §2) | Partial teardown: account/token/snapshot/indexes cleared; `verify_rows` (capacity), `backed_up`, `detail`, `plan_preview`, controls/flows above retained. After disconnect the user is on Connect yet O(last-run) verify rows + coverage set remain resident until next verify/login replaces them. | O(repos) post-disconnect | leak-class retention | Full clear list in §2 row. Low risk. |

## (5) Services: whole-file vs streaming

| file:line | pattern | scaling | class | fix sketch + risk |
|---|---|---|---|---|
| `archive.rs:154,167-181` ZIP write | **Streaming**: 1 MiB buffer, `read`→`zip.write_all` chunks; file contents never fully in RAM. Discovery phase (101-146) retains `dirs+entries+files: Vec<PathBuf>` for the **whole destination tree** and `zip_name()` allocs a `Vec<String>` per component-join, called per entry (130) and per file (163) — for a 1,000-repo destination with ~10⁵ files that's O(files) PathBufs (est. tens of MiB) during archiving only, freed on return/cancel. | O(1) content; O(files) path list transient | by-design (needs two passes for progress) | Could stream discovery+write in one pass (lose exact “i/n” total). Medium risk to progress UX; only if benchmark archives huge trees. |
| `http.rs:16,94-104` | Whole body `read_to_string` capped at **32 MiB** (98-99), then `serde_json::from_str` builds a second full `Value` tree while the body `String` is still alive (104; body freed at fn return). Peak ≈ body + tree (est. 2–3× body). Sequential per worker; 32 MiB is the *cap for a hostile endpoint*, legitimate pages (~100 repos) are ~10² KiB. No streaming JSON parse. | O(body) ≤32 MiB transient per request | by-design with cap | `serde_json::from_reader` on the limited reader would halve peak. Low risk, small win; do only if hostile-endpoint peak matters. |
| `github.rs:53-59,88-126` | Per page: body→`Value`→`parse_array` clones each item `Value` again (57) → typed Vec → `extend` into the retained all-repos Vec (105). Transient ~3× page size per page; retained = final O(repos) (see §2). Sequential pagination, no parallel pages. | O(repos) retained by-design | by-design | `from_value` consuming owned array (`value.into_iter()`) removes the clone — trivial change if touched. |
| `store.rs:52,104` + `profile.rs:749-798` | Profile load: `read_to_string` whole file → full `Value` tree (750) → typed `Profile` cloning `extra` maps/`backup_history` raw objects (`take_extra` clones values 51-56; `HistoryEntry::from_value` clones the object 633-636) → tree dropped. Save: `to_json()` builds a fresh whole `Value` tree (cloning every history `raw` map 640, all extras 574-576,795) → one big `String` (797) → `write_all` (store.rs:104). Peak ≈ 2–3× profile size, **on the GPUI/main thread**, called by `persist()` on every settings toggle/preset/theme change (`app.rs:792-800`). Profile is normally KBs; pathological only via uncapped presets/failedRepos/extras (§2). `extra` unknown-key preservation (downgrade-safety) inherently retains unknown subtrees verbatim for life. | O(profile) ×2–3 transient per persist | by-design | None realistic; cap failedRepos (above) bounds the worst case. |
| `git.rs:97-170` | Output: shared tail buffer capped **64 KiB** with `drain(..excess)` per chunk (160-164) (O(cap) memmove per 8 KiB chunk — CPU churn, bounded), final text tail-capped 4,096 chars (137). Dual readers joined per call. Exemplary bounding; same pattern missing in verify/backup channels. | O(64 KiB) per git child × ≤8 | by-design good | None. |
| `backup.rs:149,228` internal channels | Worker→engine `sync_channel(64)` + `try_send` (drop-on-full) — correct coalescing. ZIP result `std::mpsc::channel` (228) single-value — fine. `folder_chosen` ExportHistory writes CSV via `history_csv` building one String for ≤50 entries (`profile.rs:675-701`, `app.rs:1230-1231`) — trivial. | O(1)/O(history) | by-design good | None. |

## Repeated-operation leak-hunt designs for the benchmark

Each: drive the operation N× (recommend ≥20 cycles, or ≥5 for backup),
settle 5–10 s idle, record VmRSS + `/proc/<pid>/smaps_rollup` (Heap/RssAnon)
after cycles 1, 5, 10, N; leak signature = monotonic growth **after**
warm-up cycle 1, not first-cycle growth. Use the loopback fixture account
with ≥1,000 generated repos where noted; all via public UI input only.

1. **Verify ×20** (eligible set = 1,000 repos with real/fixture dirs):
   tests O(n²) cloned-row channel + `verify_rows` capacity retention.
   Pass: RSS after cycle ≥5 flat vs cycle 5 (±5%). Also sample RSS *during*
   a cycle to catch transient queue pile-up (thread-count from
   `/proc/<pid>/task`).
2. **Backup ×5** (1,000 tiny local clones, concurrency 8, ZIP on):
   tests unbounded snapshot queue, 3× repo copies, snapshot retention,
   history growth. Sample during run (peak) and after settle; then
   disconnect and re-sample (tests logout retention of §2/§4).
3. **Login/refresh ×20** (fixture, 1,000 repos): no-cancel zombie overlap
   test — trigger refresh, wait 1 s, disconnect (generation bump), login
   again immediately; watch thread count + RSS for stacked fetch workers.
4. **Disconnect→login ×10**: asserts account/indexes/snapshot actually
   freed; specifically probes the un-cleared `verify_rows`/`backed_up`/
   `detail` (run a verify first, then cycle disconnect/login).
5. **Destination-field typing** (type/paste 50 chars slowly, 1,000 repos):
   per-keystroke `plan()` clone+stat churn (§3) — expect CPU spike, and
   RSS high-water creep across cycles if allocator retains.
6. **Repository page soak**: open Repositories (table↔grid ×10), open/close
   owner dropdown with many distinct owners, scroll the uniform list
   top↔bottom ×10, open/close detail drawer ×20 — probes per-render
   `GitHubRepo::clone`, dropdown element accumulation, tooltip entities.
7. **Connect-screen nav soak** (baseline control): Dashboard↔Repositories↔
   Backup(tabs)×100 with account loaded, then disconnect, ×10 — isolates
   monolith retention from framework frame churn; compare against the
   198 MiB fresh-profile Connect baseline.
8. **Close-during-verify**: start verify on 1,000 repos, close window
   mid-run; record process exit time and whether threads extend lifetime.
   Repeat close-during-backup (StopAndQuit path) as control (expect
   orderly cancel → quit).
9. **OAuth poller churn**: start device flow, cancel ×10 (generation bumps,
   ticker/poller self-terminate ≤ interval+1 request) — thread count must
   return to baseline each cycle.
10. **Profile persist stress**: toggle theme/notifications ×100 (each calls
    `persist()`→whole-profile serialize+fsync on UI thread) with a profile
    seeded with 50 history entries incl. large `failedRepos` — watch for
    RSS creep from repeated 2–3× profile transients.

## Unresolved / not observable statically

- Whether GPUI 0.3.0 `surface`/`spawn_in` detached tasks are cancelled on
  window close, and what `cx.listener`/subscriptions retain internally
  (weak-by-design inferred from API shape, not verified in framework
  source — not in workspace). Affects §4 orphan-thread durations only;
  process-exit bound holds regardless (single window).
- GPUI framework caches: text shaping/glyph atlas, image/texture cache
  (`icon: Arc<Image>` app.rs:250,334-337 stores encoded bytes via
  `include_bytes!.to_vec()`; decoded texture lives in GPUI). Plausible
  contributors to the fixed idle baseline; needs a runtime allocator
  profile (heaptrack/valgrind absent on this host per lead context).
- Exact per-`GitHubRepo` byte size and multiplicities at 1,000 repos —
  estimates above are field-count based; benchmark can measure by
  injecting fixture accounts of 10/100/1,000 repos and diffing RSS.
- Allocator behaviour (glibc arena retention of churned heap, thread
  stack touching) — static analysis cannot say whether §3 churn becomes
  retained RSS; test designs 5–7 above are built to answer exactly that.
