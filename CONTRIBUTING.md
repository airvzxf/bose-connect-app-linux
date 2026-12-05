# Contributing

❤ Contributions of this project are always welcome!

Follow this simple steps to start the adventure:

- [Create a GitHub issue first][new-issue] for new features, changes, bugs,
  doubts, questions or issues.

- Do you want to get your hands dirty? Fork the main branch of the project,
  create a new branch, hack your changes and create a pull request.
    - [Fork a repo][fork-a-repo].
    - [Make a pull request][about-pull-requests].
    - [General information][contribute-github].

- Check the [developer notes][development-notes] to get more familiar with the
  project idea, and structure.

- Optional, we can have a Google meeting to discuss the changes, also we can
  share the screen.

## Translating the GUI

The graphical interface (`crates/bose-connect-gui`) uses [Fluent][fluent].
Each language is one file in `crates/bose-connect-gui/locales/`, named
after its language code: `en.ftl` (English, the source language and the
fallback), `es.ftl` (Spanish). The GUI follows the desktop language
(`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`) and shows English for
anything a translation lacks.

To add a language, for example French:

1. Copy `en.ftl` to `fr.ftl` (`pt-BR.ftl` for a regional variant).
2. Translate the text after each `=`. Keep the message ids (left of
   the `=`), the `{ $name }` arguments, and the brand names (Bose,
   Bose Connect, BlueZ, RFCOMM) as they are.
3. Run `cargo test -p bose-connect-gui`: it fails if a file does not
   parse or does not have exactly the messages of `en.ftl`.
4. Check it in the window: `LC_ALL=fr_FR.UTF-8 cargo run -p
   bose-connect-gui`. Without a Bose device, add
   `BOSE_CONNECT_GUI_SIMULATOR=1` to see every setting.

No code change is needed: the build embeds every `.ftl` file it finds.
When you add or change a message in the code, add it to `en.ftl` and
to every other locale (in English if you cannot translate it); the
same test points out what is missing.

## Versioning and releases

- Version nomenclature `v1.2.20210809.9ee26d8`, this is the description for
  each `vMajorVersion.MinorVersion.Date.CommitID`.
- Each developer works on his own fork.
- Create a merge request directly to `main` branch.
- If this project grows, I'll create the branches `dev` -> `beta` ->
  `main`.

## Contact

It will be a good idea to create a Slack channel or use other platform, but
this project is very small. My personal email is `israel.alberto.rv@gmail.com`.

## Build the application

Build and test with a local Rust toolchain, as described in the
"Build and Installation" section of the [README][readme-build]. The
pull request checks run the same commands.

### Build with Docker

The `build` stage of the `Dockerfile` has the Rust toolchain and the
BlueZ headers, so it can run the checks without installing Rust. It
covers the library and the command line tool; the window needs GTK
4.22 and libadwaita 1.9, which Debian does not ship yet.

```bash
docker build --target build -t bose-connect-build .

docker run --rm --user "$(id -u):$(id -g)" \
  -v "$PWD":/src -w /src -e CARGO_TARGET_DIR=/src/target/docker \
  bose-connect-build \
  cargo test --workspace --exclude bose-connect-gui --all-targets --locked
```

`CARGO_TARGET_DIR` keeps the container's build apart from the host's
`target/`. With rootless Podman, replace `--user "$(id -u):$(id -g)"`
with `--userns=keep-id` (on SELinux hosts, also mount with
`-v "$PWD":/src:Z`).

To build only the release files, see "Docker" in the
[README][readme-build].

[new-issue]: https://github.com/airvzxf/bose-connect-app-linux/issues/new

[fork-a-repo]: https://help.github.com/articles/fork-a-repo/

[about-pull-requests]: https://help.github.com/articles/about-pull-requests/

[contribute-github]: https://docs.github.com/en/github/collaborating-with-pull-requests

[development-notes]: ./DEVELOPMENT.md

[fluent]: https://projectfluent.org/

[readme-build]: ./README.md#build-and-installation
