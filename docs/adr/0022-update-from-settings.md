# Torii updates itself from Settings, without a signing key

Until 0.11.0 the learner had to open GitHub, download `setup.exe` and run it over the old version. Now **Settings → Cập nhật** looks for a newer release, and one press downloads its `setup.exe`, closes Torii, installs and opens it again.

The app asks GitHub's own API for the newest release, compares its version, and checks the installer against the size and sha256 that GitHub worked out when the file was uploaded. The download is the one the Parts use (ADR 0015), so it goes on where it stopped. `setup.exe` already knew `/P /UPDATE /R` (ADR 0018).

## Considered

- Tauri's updater plugin: it wants every release signed with a private key that must never be lost, kept as a secret of the repository. The app is not signed for Windows either, so the key would protect only against somebody who can change our GitHub releases, and that person could already offer a bad installer on the release page. It can be added later; versions out by then would still update the present way.
- Looking for updates in the background, with a mark on the sidebar: the learner asked for it in Settings, and the app contacts nobody without a reason. It asks only when that tab is opened.

## Consequences

- Whoever controls the GitHub account controls the updates.
- A release needs its `*-setup.exe` with GitHub's `digest`. Without one the tab only links to the release page.
- An `.msi` install is replaced by the `setup.exe` one, and Windows asks for an administrator to remove it. The shortcuts go with the `.msi`, so there setup.exe runs without `/UPDATE` and makes new ones.
- The portable copy cannot update itself: the tab opens the release page.
- It does not start while captions, translation or a conversion run.
- 0.11.0 and older have no such tab: one last update by hand.
- `TORII_RELEASES` points the app at another address, for `scripts/try-app.mjs`, which updates the installed app on Windows.
