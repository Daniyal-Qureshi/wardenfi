# Contributing

Thanks for helping! The most valuable contribution is **support for another
router**, because every brand's admin panel works differently.

## Ground rules

- Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo test --workspace` before opening a pull request. If you changed
  `app/ui/`, also run `npm run check`. CI runs all of them.
- Rust code follows the
  [Google Rust style guide](https://google.github.io/styleguide/rustguide.html):
  one `use` per module, call functions through their module, no abbreviations,
  and doc comments on everything public in `router-core`.
- Keep comments that explain *why* something is done. Skip ones that repeat the code.
- **Never commit real passwords, session cookies, MAC addresses or IPs** from
  your network. Use made-up values like `aa:bb:cc:dd:ee:01` in tests.

## Adding a router

1. **Capture how its admin page works.** Open the router's admin page in Chrome,
   then **DevTools → Network**. Log in, open the connected-devices page and
   block or unblock a device. Note for each request:
   - URL and method (GET/POST)
   - form fields or JSON body
   - how the password is sent (plain, base64, hashed…)
   - what marks a logged-out reply (often a redirect to the login page)

   Before sharing captures in an issue, **remove your password, cookies, MAC
   addresses and IPs.**

2. **Write the adapter.** Create `router-core/src/<brand>.rs` implementing the
   `Router` trait (`huawei.rs` is a complete example):
   - `login` creates a session; return `RouterError::Auth` for a wrong password.
   - `devices` returns `RouterError::SessionExpired` when the router logged you
     out. The session layer then logs in again and retries once.
   - `set_blocked` should check afterwards that the router applied the change.
   - `capabilities()` must be honest. The UI hides buttons for unsupported features.

3. **Register it.** Add a `Brand` variant in `router.rs`, a match arm in
   `connect()` in `lib.rs`, a `BrandArg` in the CLI, and an `<option>` in
   `app/ui/index.html`. If the admin page has a recognisable marker, add it
   to `detect.rs`.

4. **Test it.** Add parser tests with sanitised sample responses (see the tests
   in `huawei.rs`), and an emulator test that serves your router's pages over
   HTTP (see `router-core/tests/huawei_emulator.rs`). Then try it on your
   router with the CLI:

   ```sh
   export WARDENFI_PASS='…'
   cargo run -p wardenfi-cli -- --brand <brand> --url http://192.168.1.1 --user admin devices
   ```

   Test blocking on a device that is **offline**, so nobody is cut off.

5. **Update the router table** in `README.md`.

## Changing the app

- App logic that talks to the router (meetings, rules, saving state) can be
  tested with the fake router in `router-core/src/fake.rs`. See the tests in
  `app/src-tauri/src/meeting.rs` and `store.rs`.
- If you change the format of `settings.json` or `runtime.json`, bump
  `FORMAT_VERSION` in `store.rs` and handle older files in `load_all`.
