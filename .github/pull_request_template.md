<!--
Title: what changes for someone using the app, with the area first if it helps.
  Good: "Duplex: back sides stay in order after a jam"
  Not:  "Fix interleave.rs"

One PR, one change. Lines inside these comment marks don't show up; delete any section that doesn't apply.
-->

<!-- What was wrong or missing, and what the app does now, in a sentence or three. Link the issue if there is one: "Fixes #13" if this fixes all of it, "Refs #13" if it's one part. -->


### Changes

<!-- What you changed and where, one bullet per change, with the file or function. Say why wherever the code alone doesn't. -->

-

### Checked

<!-- What you actually ran and did. "It builds" is not a check: say what you scanned or clicked in the running app, and what happened. For a bug, how you reproduced it before the change. -->

- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test`
- [ ] End-to-end tests (`cargo test -- --ignored`, see CONTRIBUTING.md), if scanning, PDFs or updates changed
- Ran the app on: <!-- distribution, desktop, Wayland or X11 -->
- Scanner: <!-- vendor, model, SANE backend (brother4, epsonds, airscan, …), USB or network -->
- What I tried:

### Screenshots

<!-- For anything you can see: before and after. Delete this section otherwise. -->

### Not covered

<!-- Anything a reviewer might expect that this PR leaves out: scanners you couldn't test, known limits, follow-ups. Delete if there's nothing. -->
