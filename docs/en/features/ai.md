[Documentation](../README.md) > Features > AI in the editor

# AI in the editor

Nothing here runs or sends anything until you use it.

## Assistant

**MCP > Assistant...** opens a chat about the open map. Write what to do, for example "make a room 512 by 512 with a door to the north". It edits the map with the tools of the editor, and `Ctrl+Z` undoes each change. `Enter` sends, `Shift+Enter` starts a new line.

It runs a program you install and sign in to once:

| Program | Works with |
|---|---|
| [Claude Code](https://claude.com/claude-code) | a Claude subscription or key, or a local model |
| [Codex](https://github.com/openai/codex) | a ChatGPT subscription or key |

**A local model:** under the gear, put the address of a server that speaks the Anthropic API into **Local server**, for example `http://127.0.0.1:8080` for `llama-server` of llama.cpp. Choose a model that can call tools. Claude Code must be installed, but nothing goes to Anthropic.

Your messages and what the assistant reads from the map go to the service you chose. The first message switches on the [MCP server](../reference/mcp-server.md) of the window. Publishing, installing, deleting files and starting the game are off in the chat: use the buttons.

## Generate a texture

The stars in the **Textures** tab open the window. Describe the texture and click **Generate**. With **Seamless** on, the borders are blended and the preview shows the texture 2 by 2. **Use as texture...** opens the [image import](custom-texture-folders.md).

| Service | What to set |
|---|---|
| **ComfyUI** on your computer | **Model**: the name of a checkpoint file. For models that need another graph (Flux and others) choose a **Workflow** saved in ComfyUI with **Export (API)**, with `%prompt%` in its text field. |
| **OpenAI or compatible** | The address, a key when it needs one, and the model name. Also works with local programs that have this API, like stable-diffusion.cpp. |

Online services may charge for each picture. The key is kept in a file that only you can read, not in the settings, belongs to one address, and is never sent over plain `http` to another computer.
