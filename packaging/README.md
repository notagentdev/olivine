# Packaging

The icon of `assets/app-icon/` in the places each system takes it from: the
window of the vault picker, the macOS app bundle, the Linux desktop entry and
the Windows program file. Everything here is a development build: no installer,
no signing, no release profile.

The app has a command line program of its own, `olivin-cli`: it calls the agent API of a running app from a
shell or a script, and serves that API to an agent as MCP tools. `cargo build -p olivin-cli` makes
`target/debug/olivin-cli` (`olivin-cli.exe` on Windows).

## macOS

```sh
packaging/macos/bundle.sh
open target/debug/Olivine.app
```

`bundle.sh` builds the app in the dev profile and writes `target/debug/Olivine.app`: the programs in
`Contents/MacOS/olivin` and `Contents/MacOS/olivin-cli`, `Info.plist` (`org.olivin.Olivin`, the icon file
`Olivin` and the icon name `Olivin`), and `assets/app-icon/Assets.car`, `assets/app-icon/Olivin.icns` and
`packaging/THIRD-PARTY-NOTICES.md` in `Contents/Resources/`. The bundle carries the icon of the app in the Dock
and in the Finder.

macOS 26 takes the icon from `Assets.car` (the key `CFBundleIconName`): it is compiled from the Icon Composer
file `assets/app-icon/Olivin.icon` and fills the icon shape of macOS 26. Older systems take `Olivin.icns` (the key
`CFBundleIconFile`). A `.icns` alone is drawn by macOS 26 on a grey or white plate, because its picture does not
fill that shape.

A link in a folder of the PATH calls the program of the bundle from any shell, and it follows a rebuild:

```sh
ln -sf "$PWD/target/debug/Olivine.app/Contents/MacOS/olivin-cli" ~/.local/bin/olivin-cli
olivin-cli methods
```

A program that runs outside a bundle (a `cargo run`) gets the generic icon: gpui 0.2.2 has no call that sets
the Dock icon of a running program, and there is no way to set it without `unsafe` code, which this workspace
forbids. Run the bundle instead.

## Linux

```sh
cp target/debug/olivin target/debug/olivin-cli ~/.local/bin/          # or anywhere on the PATH
packaging/linux/install.sh
```

`install.sh` copies `assets/app-icon/png/olivin-<size>.png` to
`~/.local/share/icons/hicolor/<size>x<size>/apps/olivin.png` for the sizes 16 to 512, and
`packaging/linux/olivin.desktop` to `~/.local/share/applications/`. The desktop entry names the icon `olivin`
and the program `olivin`, and its `StartupWMClass` is `olivin`: the window is given the application id
`olivin` by `main.rs`, so the desktop environment shows the entry's icon for the window and groups the two.

`XDG_DATA_HOME` is used instead of `~/.local/share` when it is set. The icon cache of the desktop
environment is not rebuilt; log out and in again if the old icon stays.

## Windows

Nothing to run: `crates/olivin/build.rs` puts `assets/app-icon/olivin.ico` into the program file as resource
1 while building for Windows, and that is the number gpui's window class loads the icon by. It uses
[`winresource`](https://crates.io/crates/winresource), which needs `rc.exe` (MSVC) or `windres.exe`
(the GNU toolchain) on the machine that builds. On every other target the script only records what it
watches. An Explorer icon cache can keep an old icon for a while after a rebuild.

The command line program is a program file of its own, `target\debug\olivin-cli.exe`, with no console of the
app in front of it: put it in a folder of the PATH beside `olivin.exe`, as on Linux.

## Agents

The skill `skills/olivine/SKILL.md` teaches an agent to use a running Olivine through `olivin-cli` or MCP:
the vault and the profile, the method list, the params, the MCP client lines and four worked examples. The
installation copies it into the folders the agents look in: `~/.claude/skills/olivine`, `~/.codex/skills/olivine`
and `~/.agents/skills/olivine`. Only the folders that exist are used: the script never makes a root folder that
is not there.

```sh
packaging/macos/install.sh     # macOS: bundle, /Applications, PATH link, skill
packaging/linux/install.sh     # Linux: icons, desktop entry, skill
```

`packaging/macos/install.sh` also puts the app in `/Applications`, tells Launch Services (`lsregister -f`) and
links `olivin-cli` into `~/.local/bin`; it warns when that folder is not on the PATH. The bundle carries the skill
as `Contents/Resources/skills/olivine/`. On Linux the programs go on the PATH by hand, as above.

The agent still needs an app that runs and a token: the user turns the server on and grants a token or a profile
on the settings page "Agents". `olivin-cli app.access` shows what a profile may do.

A client that speaks MCP gets one tool per method of the API (`files_read`, `search_query`, …):

```sh
claude mcp add olivine -- olivin-cli mcp          # Claude Code
```

```toml
# ~/.codex/config.toml
[mcp_servers.olivine]
command = "olivin-cli"
args = ["mcp"]
```

On Windows nothing is copied: put `olivin-cli.exe` on the PATH and copy `skills/olivine/` into
`%USERPROFILE%\.claude\skills\olivine` (or the folder of the agent in use) by hand.

## Notices

`packaging/THIRD-PARTY-NOTICES.md` has the notices of what other projects give to the program: the font of the
typeset math, the syntax definitions of the code colours, the renderer of the diagrams. The macOS bundle
carries it. On Linux and Windows nothing is packaged, so nothing carries it there yet. The licence texts of
the Rust crates in `Cargo.lock` are not collected: a package that goes to other people must add them.

## What has not been run

- macOS: only the bundle was made and checked on this machine (`plutil -lint`, the program starting and
  ending by itself, `olivin-cli methods` printing the method list). Nobody has looked at the icon in the Dock
  or the Finder. The link into a folder of the PATH was written, not made.
- Linux: no desktop entry was installed on a real desktop, and no icon was seen in a dock or a file manager.
  `olivin-cli` was not built or put on a PATH there.
- Windows: the resource was not built at all: no Windows machine, and no `rc.exe` or `windres.exe` here.
  `olivin-cli.exe` was not built there either, and the skill was not copied there.
- `packaging/macos/install.sh` was not run: it writes into `/Applications` and the home folder. The CLI lines of
  Claude Code and Codex were checked against their documentation, not by a call.
