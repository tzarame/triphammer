[Русский](README.ru.md) | English

# Triphammer

A map editor for the Source engine (Half-Life 2, Garry's Mod and other Source games) for Linux and Windows. It opens and saves the usual `.vmf` files, compiles them with its own compiler, and leaves more room for the map than for the panels.

**This is a test version.** Keep copies of your maps.

Triphammer is a fork of [Hammer Pro](https://github.com/oracleidt/hammerpro) by the HammerPro contributors. It keeps its settings in a folder of its own, so both can be installed side by side. It does not check for updates. The pages in `docs/` still say Hammer Pro in many places.

## Install

You need a graphics card with Vulkan (or DirectX 12 on Windows), and the game, installed through Steam.

Ready-made files: the [Actions](https://github.com/tzarame/triphammer/actions) tab, the latest successful build, **Artifacts** at the bottom of its page. You must be signed in to GitHub.

| System | How |
|---|---|
| Windows 10, 11 | Unpack the `.zip` and start `triphammer.exe`. |
| Debian 12, Ubuntu 22.04 or newer | `sudo apt install ./triphammer_*_amd64.deb` |
| Arch | In `packaging/arch`: `makepkg -si` |
| Any Linux, from this folder | `packaging/install.sh` builds it and installs it for you alone, without root. `--uninstall` removes it. |

Building needs Rust 1.95 or newer and a C compiler: `cargo build --release -p hammerpro`.

## First steps

1. The first start asks for the language, your usual keys and the game.
2. `Ctrl+O` opens a map. `Shift+B` draws a block, `Shift+E` places an entity, `Shift+A` puts textures on.
3. `F9` compiles the map and starts it in the game.

`Ctrl+P` finds any command, `F1` shows every shortcut. More: [your first map](docs/en/getting-started/first-map.md) and [the documentation](docs/en/README.md) ([Русский](docs/ru/README.md), [Français](docs/fr/README.md)).

## With your own AI

Off until you use it. See [AI in the editor](docs/en/features/ai.md).

- **Assistant** (menu MCP): a chat that sees the map and edits it. It works with your Claude or ChatGPT subscription through Claude Code or Codex, or with a model on your own computer.
- **Generate a texture** (the stars in the texture panel): from a description, with your own ComfyUI or an online service.

## Found a problem?

Tell us what you did, what happened, and attach the log: **Help > Report an issue**, or the `Triphammer/logs` folder in `~/.local/share` on Linux and `%LOCALAPPDATA%` on Windows.

## License

MIT, see [LICENSE](LICENSE). Not affiliated with Valve or Facepunch Studios. Source, Hammer, Half-Life and Garry's Mod are trademarks of their owners; no game content is included.
