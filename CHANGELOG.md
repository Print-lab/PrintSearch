# Changelog

**English** · [Français](CHANGELOG.fr.md)

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [0.6.0] - 2026-12-30

### Added
- The Like and online Collection buttons are hidden by default until a Thingiverse or Printables account is connected.
- **Security:** pages from other sites can no longer call the API or start a Thingiverse login, the interface cannot be framed, and results only keep web links.
- **API key and MCP server** (*Settings → API key and MCP*): a per-person key opens `/api/search` and `POST /mcp` (tools `search_models`, `get_library`); `printsearch mcp` serves MCP on standard input/output.
- Back-to-top button, an option to hide the Like and online Collection buttons, and switches instead of checkboxes.
- The share button is an icon.
- Dependencies updated: argon2 0.6, axum 0.8, directories 6, getrandom 0.4, reqwest 0.13 (TLS now through rustls with aws-lc-rs and the system certificate verifier), tray-icon 0.29, windows-sys 0.101. Building needs Rust 1.90 or newer. Existing accounts keep their passwords.
- **Share button** on every result (system share sheet, or the link is copied).
- **Theme**: follow the system (default), light or dark, in *Settings → General*.
- On wide screens all the sites are on one line.
- **Main colour.** *Settings → General* offers six colours or a custom one (blue by default), remembered by the browser. It is not part of the settings export.

### Changed
- The sites are selected with pill buttons: a coloured outline marks a selected site, the checkbox is no longer shown.

### Fixed
- Unticked sites stay unticked after switching between 3D and laser mode or reloading the page.

## [0.5.0] - 2026-12-22

### Added
- **Laser mode.** A *3D printing / Laser* switch next to the search bar (remembered by the browser) searches **laser cutting and engraving files** instead of 3D models, on the MakerWorld *Laser & Cut Models* section, on **Atomm** and on **Cults**. MakerWorld and Atomm are read with the background browser and need no account; Cults uses the same API key as the 3D mode, with the words "laser cut" added to the search because its API has no documented laser filter (a few 3D models can slip in). Likes and online collections are not available in this mode; ★ favorites and local collections work. Command line: `printsearch search "coaster" --laser`.
- **Atomm** site and icon, and a `PRINTSEARCH_ATOMM_SEARCH_URL` environment variable to set the Atomm search address (`{q}` = the search words) (the default is `https://www.atomm.com/search-result?q=<words>&type=all`), in case Atomm changes its search page.
- **Import of the settings.** *Settings → Import settings* (and `printsearch settings import <file> [--dry-run] [--no-tokens] [--no-library] [--user NAME]`) restores a file written by the export: the file is checked and previewed first, then, after confirmation, its connection tokens replace those of the same sites, its favorites and collections are **added** to yours (nothing is deleted or reordered; a collection of the same name is completed) and its interface settings are applied. The file is treated as untrusted: tokens and models are validated, unusable entries are skipped and counted, and a file from a newer format is refused with a clear message. Network access, accounts and the search browser are never imported.

## [0.4.0] - 2026-12-16

### Added
- **First-start guide.** The first time PrintSearch opens, a short guide (English, French or German) welcomes you, creates the first account (the administrator), shows how searching, ★ favorites, 📁 collections and the settings work, then disappears. *Show the guide again* in the settings replays it.
- **Accounts for several people**, normal users or administrators, added by an administrator in *Settings → Accounts* (add, change the role, reset a password, delete with or without the data). Each account has its **own** favorites and collections, search history (now kept by the server, not by the browser), likes (a liked model stays liked) and connections to the sites: liking or filing a model uses the account's own Thingiverse/… token. Accounts never see each other's data. The first account takes over the library, history, likes and connections that existed before accounts. Passwords are Argon2id hashes only; sessions are random tokens held in memory (cookie `HttpOnly`, 2 h idle / 12 h maximum), closed on sign-out, password change (the other sessions), password reset and deletion of the account; the sign-in pauses after 5 wrong passwords for an account or 15 from one address (30 s, doubling up to 15 min). The last administrator cannot be deleted or demoted.
- **Who can do what.** Once an account exists, everybody signs in, the administrator included: library, history and likes are personal and need a sign-in; a guest can only search, and only at the computer unless you allow it from the network. The settings page is open to every signed-in account; the administration parts (accounts, network access, search browser, console, logs, application settings) are for administrators, on the computer running PrintSearch. Passwords are Argon2id hashes only. Lost administrator password: stop PrintSearch and run `printsearch admin reset`.
- **Network access** (*Settings → Network access*, administrators): let the other computers of the local network use PrintSearch with their own account — applied at once, without restarting — with the address to type shown in the settings, extra host names (private IP addresses, `.local` names and plain names work by themselves), and an option to let the network search without an account. Off by default; `PRINTSEARCH_BIND` still takes precedence. The connection is plain HTTP: the settings say so and ask for confirmation. **Administration (accounts, network, search browser, console, logs, OAuth login) is refused to other computers, whatever the account.**
- **Export of all the settings** (JSON): *Settings → Export the settings*, or `printsearch settings export [path] [--secrets] [--library] [--user NAME]`. Contains your connected sites, account name and role and the browser-side preferences (and, for an administrator, the search browser, network access and list of accounts); the connection tokens and the library are included only on request (tokens need your password and a warning is shown; on Linux and macOS the file written from the terminal is then readable by you only). No password or hash, and no search history, is ever exported.
- **Packages and releases built on GitHub.** A GitHub Actions workflow (`.github/workflows/build.yml`) runs the tests on Linux, macOS and Windows and builds the **Linux** `.deb` and `.tar.gz`, the **Windows** `.zip` (`printsearch.exe`, with its icon) and one **universal macOS** binary (Apple Silicon + Intel, signed ad hoc, macOS 11 or later). When a `v…` tag is pushed, it attaches them, with their checksums and the release notes taken from these changelogs, to a GitHub release.
- Commands: `admin status` (accounts and network setting), `admin reset` (removes the administrator accounts and turns network access off; PrintSearch must be stopped), `--user NAME` for `favorites`, `collections` and `settings export` when there are several accounts.

### Changed
- **Upgrading from 0.3.5 loses nothing.** Until you create an account, PrintSearch works exactly as before. The first account (created by the guide at the first start, or in the settings) takes over the library, favorites, collections, likes, connections to the sites and search history you had.
- The search history is now kept by the server for each person, not by the browser (the history of your browser moves to the first account).
- Faster and lighter: the page is sent with a fingerprint (`ETag`), so a browser that already has it receives nothing; the icons are cached for a day; the library file is written only when something really changed, without copying and comparing the whole library on every click; the release build uses link-time optimisation and strips the binary.

## [0.3.5] - 2026-12-11

### Added
- **Local favorites (★) and collections.** Every result card has a **★** button to keep the model in your favorites, and a **📁 My collections** button to put it in one or several collections of your own (create them on the spot). A new **★ My library** page (button next to ⚙, `#bibliotheque`) lists your favorites and each collection, with a filter box, rename / delete for collections, *Remove from this collection*, and an **Export (JSON)** button. Works for all six sites.
- Everything is stored **on your computer** in `library.json` (data folder, next to the logs), not on the sites, and keeps the title, author, picture, price and counters seen when you saved the model, so the library is readable offline. The file is repaired if edited by hand and set aside as `library.json.bad` if corrupted; it is limited to 10,000 models and 200 collections.
- Commands `favorites` (`favorites remove <site> <id>`) and `collections` (`show`, `new`, `rename`, `delete`, `remove`, `export`) in the terminal and the console; `status` shows the library size. The command line and the running application share the same file.
- The library is **reserved to the computer running PrintSearch**: other computers reaching a network-listening server cannot read or change it, and the interface hides the ★ buttons for them.

### Fixed
- A search result with **no identifier or address** (for example a Cults answer without a short link) is ignored: such results used to collapse into a single card and could not be opened. Thingiverse API results without a `public_url` now get their address built from the model number, and Cults falls back to the page address for the identifier.
- The `like` and `collect` commands (terminal and console) now check the identifiers before putting them in an API address, as the web interface already did.

### Changed
- Two quick clicks on ★ / 📁 are applied in the order of the clicks; the library page draws 60 cards at a time (*Load more*) so that a large library stays fast; the library file is not rewritten when a request changes nothing, and it is read and written off the server's main threads.
- The online Thingiverse button is now labelled **＋ Thingiverse collection**, to tell it apart from your local collections. The `collect` command description says the same.

## [0.3.0] - 2026-11-22

### Added
- **Three new sites to search: Thangs, Cults and MyMiniFactory** (six sites in total), with their icons. **Thangs** is searched without an account by reading its results page with the background browser (title, picture and link; *Open* link only). **Cults** and **MyMiniFactory** block automated browsing (a Cloudflare bot check, bot detection) and ask applications to use their official APIs, so they are searched through those **with your own free API key** (Settings → Cults / MyMiniFactory, or `login cults3d --token <username>:<api_key>`). Until a key is saved they are skipped, with a notice instead of an error. Cults results include author, likes, downloads and price. The MyMiniFactory integration could not be tested with a real key.
- **German interface** (Deutsch), next to English and French, also used for the tray menu.
- **Network settings for a server without a screen**: `PRINTSEARCH_BIND` (listen address, default `127.0.0.1`) and `PRINTSEARCH_ALLOWED_HOSTS` (host names accepted in the `Host` / `Origin` headers). When the server listens beyond this computer, requests from **other computers are limited to searching**; accounts, console, logs, browser choice and *Quit* stay local-only.
- README section about running on a headless Linux server, with a systemd example.
- **Runs in the background with no terminal window.** On **Windows** the program no longer opens a console (it is a windowed program; run from a terminal it attaches to that terminal so commands still print). A **tray icon** (Windows taskbar, Linux notification area via StatusNotifierItem) opens the interface on left-click and offers *Open PrintSearch* and *Quit* on right-click. The menu language follows the interface language (applied at next start).
- **Started from a terminal, PrintSearch detaches by itself** (Linux): it relaunches in its own session without a terminal, gives you your prompt back and keeps running when you close the terminal. `--foreground` keeps it attached to the terminal.
- **Single instance:** launching PrintSearch while it is already running simply opens the existing one.
- **In-app console**, reached from **Settings → Advanced settings → Open the console** (a new *Advanced settings* page, which also holds the logs download), that accepts **the same commands as the terminal**, with history (↑/↓), Tab completion, `clear` and `lang en|fr`. Tokens typed in a command are masked on screen and in the log, and such commands are not kept in the history.
- **Application log** and the commands around it: `logs` (display, `-n`, `--level`), `logs export [path]` (whole log with a diagnostic header, to your Downloads folder by default), `logs path`, `logs clear`. Also **Settings → Advanced settings → Download logs**. The log records searches, errors, browser start-up, updates and crashes; it never contains tokens. It is limited to about 2 MB.
- New commands: `status` (version, browser, connections, log location) and `quit` (close the running PrintSearch).
- **Settings → Application** card with a *Quit PrintSearch* button.
- `serve --no-tray` to run in the terminal without a tray icon (Ctrl+C or SIGTERM stop it cleanly).
- Cargo feature `tray` (on by default). `--no-default-features` builds a terminal-only program.

### Changed
- Messages and comments in the code are now in English, so that contributors can read them.
- **Results appear site by site**: each site is queried separately, so a quick site is displayed at once instead of waiting for the slowest one. Sites that fail for the same reason (for example no browser installed) share a single error message.
- Cards only show the **Like** and **Collection** buttons on the sites where they exist (Thingiverse and Printables for Like, Thingiverse for collections); the command line and the API give a clear message otherwise.
- The Host/Origin protection now accepts the host names listed in `PRINTSEARCH_ALLOWED_HOSTS`, and the API refuses model and collection identifiers that are not made of letters, digits, `-` and `_`.
- At most **three pages are read at the same time** by the background browser, so that searching five browser-read sites at once does not overload it.
- `printsearch` (no argument) and `serve` now start the background application. The `.desktop` launcher uses `Terminal=false`.
- The background browser is no longer started at launch: it starts on the first search that needs it and is **closed after 10 minutes without use**, so a resident application does not keep a browser open for days.
- Shutdown is clean: the background browser is closed and the server stops within 6 seconds.
- The console is no longer a button on the main screen nor a tray menu entry: it moved to **Settings → Advanced settings**.
- Command-line help and messages are now in English (the web interface keeps its English / French switch).
- READMEs: tray icon, console, commands, logs, troubleshooting.

### Fixed
- A **browser process could be left running** after a command-line search or when the app was closed.
- A **corrupted `config.json`** prevented the app from starting; it is now set aside as `config.json.bad` and the app starts with defaults.
- The Thingiverse OAuth return page accepted any authorization code: it now only accepts one when the login was started from the application (within 10 minutes).
- Model and collection identifiers are validated before being placed in API addresses, and requests to the local API are limited to 64 KB.
- A blocked terminal could freeze logging in other threads.
- Closing the terminal of a PrintSearch started with `--foreground` or `--no-tray` now stops it cleanly (SIGHUP is handled) instead of crashing.

### Notes
- **macOS** has no tray icon in this version (it runs in the terminal).
- On **GNOME**, the tray icon needs the *AppIndicator and KStatusNotifierItem Support* extension. Without a tray, the app still runs; use the web interface or `printsearch quit`.
- On Windows, the tray icon may be hidden in the overflow area (`^`); drag it to the taskbar.

## [0.2.0] - 2026-11-20

### Added
- **Choice of the browser used for searches.** MakerWorld (and Thingiverse without a token) are read with a Chromium-based browser running in the background. You can now pick it in **⚙ Settings → Browser used for searches**: *Automatic*, a detected browser (**Chrome, Edge, Brave, Vivaldi, Chromium**) or a **custom path**. Chrome is no longer required: **Edge, preinstalled on Windows, is enough**.
- `printsearch browser` command to list detected browsers and select one (`auto`, `chrome`, `edge`, `brave`, `vivaldi`, `chromium` or a path).
- **Application icon embedded in the Windows `.exe`** (`build.rs`, `packaging/printsearch.ico`). If the icon cannot be embedded (for example `windres` missing when cross-compiling), the build still succeeds and prints a warning.
- **Progressive results:** each site is queried separately, so fast sites (e.g. Printables) appear immediately instead of waiting for the slowest one. A progress message shows how many sites have answered, and an error on one site no longer hides the others.
- **Update check** against the GitHub repository: *Settings → Updates → Check for updates*, the `printsearch update` command, and an optional check at startup (on by default, can be turned off) that shows a dismissible notice when a newer version exists. It reads the latest published release (falling back to the public releases page if the API rate limit is reached) and never downloads or installs anything.
- `printsearch --version`.
- This changelog, in English and French.

### Changed
- Results are merged client-side (sites interleaved, then sorted by likes or downloads when requested). Result cards already on screen are reused: no flicker, and their entrance animation is no longer replayed. The same model appearing twice is shown once.
- A single HTTP client is shared by the whole program (connection reuse) and now has timeouts: 8 s to connect, 25 s per request.
- The page cache of the browser reader is capped (40 entries) and expired entries are purged.
- HTTPS connections now also trust the operating system's certificate store (not only the bundled one), so the app works behind company proxies and antivirus programs that inspect HTTPS.
- The configuration file is written atomically (temporary file then rename).
- The `.deb` package now recommends Edge and Brave as well as Chromium and Chrome.
- The maintainer and author of the package are now **Print-lab**.
- READMEs updated (browser choice, Windows icon, cross-compilation from Linux, `rustfmt` requirement for building).

### Security
- The local server now rejects any request whose `Host` is not `localhost:8787` / `127.0.0.1:8787`, and any request with a foreign `Origin`. This protects against malicious web pages opened in your browser (CSRF and DNS rebinding), which could otherwise have called the local API, for example to change the browser executable.

### Fixed
- **Hang when the selected browser is not a real browser** (wrong path, non-Chromium program): the launch could block forever and freeze later searches. Launch now fails after 35 s with a clear message, a failed launch is remembered for 20 s instead of being retried in a loop, each browser call has a 10 s timeout, and a page read is capped at 75 s.
- A search started with no site selected could still display the results of the previous search.
- A panic in one thread can no longer permanently disable the browser reader (poisoned locks are recovered).
- Starting a second instance now reports a clear message when port 8787 is already in use.

### Notes
- Firefox and Safari cannot be used for searches (the reader needs a Chromium-based browser).
- Building requires `rustfmt` (included in a normal `rustup` install) because of the `headless_chrome` dependency.
- Unchanged limitations: the Printables and MakerWorld endpoints are unofficial, and Like / collections remain experimental (see the README).

## [0.1.0]

Initial release.

### Added
- Search across **Thingiverse, Printables and MakerWorld** from a local web interface and a command-line mode.
- Filters (sites, price, sort, minimum likes and downloads, results per site) with automatic re-search, pagination ("Load more") and animations.
- Like and add-to-collection actions (experimental), connection to sites from a Settings page (Thingiverse App Token or OAuth, Printables Bearer token).
- English and French interface (English by default) and a search history that can be turned off.
- Packaging: `.deb` metadata, launcher and icon; Windows build. Released under the GPL v3.

[0.6.0]: https://github.com/Print-lab/PrintSearch/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/Print-lab/PrintSearch/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/Print-lab/PrintSearch/releases/tag/v0.4.0
[0.3.5]: https://github.com/Print-lab/PrintSearch/releases/tag/v0.3.5
[0.3.0]: https://github.com/Print-lab/PrintSearch/releases/tag/v0.3.0
[0.2.0]: https://github.com/Print-lab/PrintSearch/releases/tag/v0.2.0
[0.1.0]: https://github.com/Print-lab/PrintSearch/releases/tag/v0.1.0
